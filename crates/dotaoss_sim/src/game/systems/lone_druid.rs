//! Lone Druid (`npc_dota_hero_lone_druid`): the persistent Spirit Bear, Entangle and the
//! Entangling Claws, Spirit Link, Savage Roar, True Form, and Spirit Bear's Shard Fetch.
//!
//! The bear is one identity per druid. Its body is a summoned unit under the foundation's
//! `SpiritBear` role and `BearWealth` bag; while it is dead its bag, talents, and own Shard
//! wait in [`LoneDruidState`] and are handed to the next body, so what it carried survives.

use dotaoss_core::heroes::lone_druid::data::LONE_DRUID_SAVAGE_ROAR_V;
use dotaoss_core::heroes::lone_druid::stats::SavageRoarForm;
use dotaoss_core::heroes::lone_druid::{
    LONE_DRUID_SAVAGE_ROAR_BEAR_DURATION, LONE_DRUID_SAVAGE_ROAR_BEAR_RADIUS,
    SPIRIT_BEAR_SUMMON_DRUID as SUMMON_DRUID, SPIRIT_BEAR_TALENTS,
};
use dotaoss_core::{Lv, ModifierKind, rules};
use dotaoss_proto::{AbilityId, EffectId, RejectReason, TalentSlot, Talents, Vec2};

use crate::game::{
    AbilityBook, AbilityState, BearSlot, Entity, HeroBodyRole, Inventory, Seat, Stats, World,
};

/// True Form on derived [`Stats`]: whoever is in it fights at the bear's melee range, losing
/// the projectile and cut to [`TRUE_FORM_ATTACK_RANGE`]. The unit definition itself is never
/// replaced, so a drafted caster keeps his own.
pub fn true_form_melee_stats(
    now: &mut Stats,
    modifiers: Option<&crate::game::Modifiers>,
    _table: &crate::game::ModifierTable,
) {
    if modifiers.is_some_and(|mods| {
        mods.active().any(|held| {
            matches!(
                held.kind,
                ModifierKind::StatMod {
                    effect: EffectId::LONE_DRUID_TRUE_FORM,
                    ..
                }
            )
        })
    }) {
        now.projectile_speed = None;
        now.attack_range = now.attack_range.min(rules::units(TRUE_FORM_ATTACK_RANGE));
    }
}

/// An Aghanim's Shard a seat can buy its Spirit Bear now. Only [`World::check_buy_bear_shard`] gives one.
#[must_use = "a permit changes nothing until it is used"]
#[derive(Debug)]
pub struct BearShardPurchase {
    /// The place of the seat in the match.
    pub seat: usize,
    pub bear: Entity,
    pub cost: i32,
}

/// The numbers of one Savage Roar: the druid's own, or his bear's at his rank, and the form of
/// the haste its victims flee with.
pub struct Roar {
    pub radius: &'static Lv,
    pub duration: &'static Lv,
    pub fear: SavageRoarForm,
}

pub const DRUID_ROAR: Roar = Roar {
    radius: &LONE_DRUID_SAVAGE_ROAR_V.radius,
    duration: &LONE_DRUID_SAVAGE_ROAR_V.duration,
    fear: SavageRoarForm::DruidFear,
};

pub const BEAR_ROAR: Roar = Roar {
    radius: &LONE_DRUID_SAVAGE_ROAR_BEAR_RADIUS,
    duration: &LONE_DRUID_SAVAGE_ROAR_BEAR_DURATION,
    fear: SavageRoarForm::BearFear,
};

/// Entangle's damage per second is paid in this many ticks per beat, which divides every
/// root duration the script has into whole beats.
pub const ROOT_BEAT_TICKS: u32 = 6;
/// The reach of the bear body the druid takes in True Form.
pub const TRUE_FORM_ATTACK_RANGE: i32 = 225;

/// The bear's book in `npc_units.txt` slot order: Return, Entangling Claws, Savage Roar,
/// Summon Druid, Fetch, Demolish, and Spirit Link, with the bear's own talent tree and the
/// talents of it its slot holds.
pub fn bear_book(learned: Talents) -> AbilityBook {
    let slot = |id, level| AbilityState {
        id,
        level,
        cooldown: 0,
        auto_cast: false,
    };
    AbilityBook {
        slots: vec![
            slot(AbilityId::SPIRIT_BEAR_RETURN, 1),
            slot(AbilityId::SPIRIT_BEAR_ENTANGLE, 0),
            slot(AbilityId::SAVAGE_ROAR_BEAR, 0),
            slot(AbilityId::SPIRIT_BEAR_SUMMON_DRUID, 0),
            slot(AbilityId::SPIRIT_BEAR_FETCH, 0),
            slot(AbilityId::SPIRIT_BEAR_DEMOLISH, 1),
            slot(AbilityId::SPIRIT_BEAR_SPIRIT_LINK, 0),
            slot(AbilityId::CAPTURE, 1),
            slot(AbilityId::LAMP_USE, 1),
            slot(AbilityId::TWIN_GATE_WARP, 1),
        ],
        talent_keys: Some(&SPIRIT_BEAR_TALENTS),
        talents: learned,
        ..AbilityBook::default()
    }
}

/// Advances a Spirit Bear's stashed bag clocks across `waited` dead ticks with backpack rules:
/// active slots run at full rate, backpack slots tick at half rate unless `cooldown_in_inventory`
/// pauses them, and mutes, bottled runes, and timed items lapse normally.
pub fn advance_stashed_bear_bag(bag: &mut Inventory, waited: u32) {
    if waited == 0 {
        return;
    }
    let advance_stack = |stack: &mut crate::game::ItemStack, in_backpack: bool| {
        let paused = in_backpack
            && dotaoss_core::item_def(stack.id).is_some_and(|def| def.cooldown_in_inventory);
        let cd_step = if paused {
            0
        } else if in_backpack {
            waited / 2
        } else {
            waited
        };
        let passive_step = if in_backpack { waited / 2 } else { waited };
        stack.cooldown = stack.cooldown.saturating_sub(cd_step);
        stack.passive_wait = stack.passive_wait.saturating_sub(passive_step);
        stack.mute = stack.mute.saturating_sub(waited);
        if let Some(rune) = stack.rune.as_mut() {
            if waited >= rune.ticks_left {
                stack.rune = None;
            } else {
                rune.ticks_left -= waited;
            }
        }
    };
    let advance = |slot: &mut Option<crate::game::ItemStack>, in_backpack: bool| {
        let Some(stack) = slot.as_mut() else {
            return;
        };
        advance_stack(stack, in_backpack);
        if stack.life > 0 {
            if waited >= stack.life {
                *slot = None;
            } else {
                stack.life -= waited;
            }
        }
    };
    for (at, slot) in bag.slots.iter_mut().enumerate() {
        advance(slot, at >= rules::INVENTORY_SLOTS);
    }
    if let Some(tp) = bag.town_portal.as_mut() {
        advance(tp, false);
    }
    if let Some(neutral) = bag.neutral.as_mut() {
        advance_stack(&mut neutral.artifact, false);
        advance_stack(&mut neutral.enchantment, false);
    }
}

impl World {
    /// The druid a Spirit Bear body belongs to.
    pub fn bear_druid(&self, bear: Entity) -> Option<Entity> {
        match self.hero_body_role.get(bear)? {
            HeroBodyRole::SpiritBear { main, .. } => Some(*main),
            _ => None,
        }
    }
    /// Whether the living Spirit Bear `bear` could learn `slot` of its own tree now: the slot is
    /// free, and its druid's level has reached the level the slot opens at
    /// ([`dotaoss_core::talent_floor`]) by what the bear learned, the druid's own tree aside.
    pub fn can_learn_bear_talent(&self, bear: Entity, slot: TalentSlot) -> bool {
        let Some(druid) = self.bear_druid(bear).filter(|_| self.alive(bear)) else {
            return false;
        };
        let Some(learned) = self.bear_talents(bear) else {
            return false;
        };
        let druid_level = self.level.get(druid).map_or(0, |level| level.0);
        slot.index() < TalentSlot::COUNT
            && !learned.has(slot)
            && druid_level >= dotaoss_core::talent_floor(slot, learned)
    }
    /// Boots of Travel 1 refuse a Spirit Bear as a target: it counts as a hero for them, so
    /// only the upgraded boots carry to it.
    pub fn bear_accepts_scroll_tier(&self, unit: Entity, tier: u8) -> bool {
        self.bear_druid(unit).is_none() || tier >= 2
    }
    pub fn check_buy_bear_shard(
        &self,
        seat: &Seat,
        bear: Entity,
    ) -> Result<BearShardPurchase, RejectReason> {
        let Some(def) = self.catalogue.sold(dotaoss_core::SHARD_ITEM) else {
            return Err(RejectReason::UnknownItem);
        };
        let waits_for_one = |slot: &BearSlot| slot.bear == Some(bear) && !slot.shard;
        if !self.lone_druid.bears.iter().any(waits_for_one) {
            return Err(RejectReason::ItemRestricted);
        }
        if seat.gold < def.cost {
            return Err(RejectReason::NotEnoughGold);
        }
        if !self.purchase_in_stock(seat.team, &[dotaoss_core::SHARD_ITEM]) {
            return Err(RejectReason::OutOfStock);
        }
        Ok(BearShardPurchase {
            seat: self.place_of(seat)?,
            bear,
            cost: def.cost,
        })
    }
    /// Override for ability upgrade grants owned by Spirit Bear rather than the druid's seat.
    pub fn bear_ability_upgrade_override(
        &self,
        entity: Entity,
        ability: AbilityId,
    ) -> Option<bool> {
        (ability == AbilityId::SPIRIT_BEAR_FETCH).then(|| self.bear_has_shard(entity))
    }
    pub fn bear_cast_slot_visible(&self, bear: Entity, ability: AbilityId) -> bool {
        match ability {
            id if id == SUMMON_DRUID.id => self.spirit_bear_scepter(bear).is_some(),
            AbilityId::SPIRIT_BEAR_FETCH => self.bear_has_shard(bear),
            _ => true,
        }
    }
    pub fn druid_spirit_stored(&self, druid: Entity) -> bool {
        self.lone_druid
            .bears
            .iter()
            .any(|slot| slot.druid == druid && slot.stored_since.is_some())
    }
    pub fn summon_druid_refusal(&self, bear: Entity, ability: AbilityId) -> Option<RejectReason> {
        (ability == SUMMON_DRUID.id && self.stored_druid_ready(bear).is_none())
            .then_some(RejectReason::Disabled)
    }
    /// The net worth of what dead bears keep for their druids' seats.
    pub fn stashed_bags(&self) -> impl Iterator<Item = &Inventory> {
        self.lone_druid
            .bears
            .iter()
            .filter_map(|slot| slot.bag.as_ref())
    }
    /// Destination Lone Druid's position while Spirit Bear holds Fetch's self-modifier.
    pub fn fetch_destination(&self, bear: Entity) -> Option<Vec2> {
        if let Some(fetch) = self
            .lone_druid
            .fetches
            .iter()
            .find(|f| f.bear == bear && self.fetch_holds(f))
        {
            return self.pos(fetch.druid);
        }
        if self.has_effect(bear, EffectId::SPIRIT_BEAR_FETCH_SELF) {
            return self.bear_druid(bear).and_then(|druid| self.pos(druid));
        }
        None
    }
}
