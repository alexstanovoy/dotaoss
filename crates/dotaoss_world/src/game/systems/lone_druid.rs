//! Lone Druid (`npc_dota_hero_lone_druid`): the persistent Spirit Bear, Entangle and the
//! Entangling Claws, Spirit Link, Savage Roar, True Form, and Spirit Bear's Shard Fetch.
//!
//! The bear is one identity per druid. Its body is a summoned unit under the foundation's
//! `SpiritBear` role and `BearWealth` bag; while it is dead its bag, talents, and own Shard
//! wait in [`LoneDruidState`] and are handed to the next body, so what it carried survives.

use dotaoss_core::heroes::lone_druid::data::{
    LONE_DRUID_ENTANGLE_V, LONE_DRUID_SAVAGE_ROAR_V, LONE_DRUID_SPIRIT_BEAR_FETCH_V,
    LONE_DRUID_SPIRIT_BEAR_V, LONE_DRUID_SPIRIT_LINK_V, LONE_DRUID_TRUE_FORM_V,
};
use dotaoss_core::heroes::lone_druid::stats::{SavageRoarForm, SpiritLinkForm};
use dotaoss_core::heroes::lone_druid::{
    LONE_DRUID_SAVAGE_ROAR_BEAR_DURATION, LONE_DRUID_SAVAGE_ROAR_BEAR_RADIUS,
    LONE_DRUID_SPIRIT_BEAR_DEMOLISH_BONUS, LONE_DRUID_SPIRIT_BEAR_ENTANGLED_BONUS,
    LONE_DRUID_SPIRIT_BEAR_SUMMON_DRUID as SUMMON_DRUID_DATA,
    SPIRIT_BEAR_SUMMON_DRUID as SUMMON_DRUID, SPIRIT_BEAR_TALENTS, SPIRIT_BEAR_UNIT,
};
use dotaoss_core::{
    Laying, Lv, ModFlags, ModifierKind, StatDelta, clamp_to_map, move_towards, rules,
};
use dotaoss_proto::RelocationCause;
use dotaoss_proto::{
    AbilityId, DamageKind, EffectId, EventKind, Fixed, Inflictor, RejectReason, SlotId, TalentSlot,
    Talents, Target, UnitKind, Vec2,
};

use crate::game::{
    AbilityBook, AbilityState, BAG_SLOTS, BearFetch, BearHurt, BearSlot, EntangleCounter, Entity,
    Event, EventVisibility, HeroBodyRole, Inventory, InventoryRole, ItemStack, Landed, Level,
    MAX_BEAR_SLOTS, MAX_ENTANGLE_COUNTERS, MAX_TRUE_FORMS, Radius, RemovalReason, Seat, Stats,
    TrueFormRun, UnitOrder, World,
};

/// True Form on derived [`Stats`]: whoever is in it fights at the bear's melee range, losing
/// the projectile and cut to [`TRUE_FORM_ATTACK_RANGE`]. The unit definition itself is never
/// replaced, so a drafted caster keeps his own.
pub(crate) fn true_form_melee_stats(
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

impl World {
    pub(super) fn clear_bear_sale_marks(&mut self, druid: Entity) {
        let Some(slot) = self
            .lone_druid
            .bears
            .iter_mut()
            .find(|slot| slot.druid == druid)
        else {
            return;
        };
        let mark = |bag: &mut Inventory| {
            for stack in bag.every_stack_mut() {
                stack.for_sale = false;
                stack.disassemble_until = 0;
            }
        };
        if let Some(bag) = &mut slot.bag {
            mark(bag);
        }
        if let Some(bag) = slot.bear.and_then(|bear| self.inventory.get_mut(bear)) {
            mark(bag);
        }
    }
}

/// The numbers of one Savage Roar: the druid's own, or his bear's at his rank, and the form of
/// the haste its victims flee with.
struct Roar {
    radius: &'static Lv,
    duration: &'static Lv,
    fear: SavageRoarForm,
}

const DRUID_ROAR: Roar = Roar {
    radius: &LONE_DRUID_SAVAGE_ROAR_V.radius,
    duration: &LONE_DRUID_SAVAGE_ROAR_V.duration,
    fear: SavageRoarForm::DruidFear,
};

const BEAR_ROAR: Roar = Roar {
    radius: &LONE_DRUID_SAVAGE_ROAR_BEAR_RADIUS,
    duration: &LONE_DRUID_SAVAGE_ROAR_BEAR_DURATION,
    fear: SavageRoarForm::BearFear,
};

/// How long after an enemy hero hurt the bear its Return stays refused.
const RETURN_LOCKOUT_TICKS: u32 = 3 * rules::TICKS_PER_SECOND;
/// Entangle's damage per second is paid in this many ticks per beat, which divides every
/// root duration the script has into whole beats.
const ROOT_BEAT_TICKS: u32 = 6;
/// The reach of the bear body the druid takes in True Form.
const TRUE_FORM_ATTACK_RANGE: i32 = 150;

impl World {
    /// The living Spirit Bear of `druid`, if it has one.
    pub(crate) fn spirit_bear_of(&self, druid: Entity) -> Option<Entity> {
        self.lone_druid
            .bears
            .iter()
            .find(|slot| slot.druid == druid)
            .and_then(|slot| slot.bear)
            .filter(|&bear| self.alive(bear))
    }

    /// The druid a Spirit Bear body belongs to.
    pub(crate) fn bear_druid(&self, bear: Entity) -> Option<Entity> {
        match self.hero_body_role.get(bear)? {
            HeroBodyRole::SpiritBear { main, .. } => Some(*main),
            _ => None,
        }
    }

    /// The talents of its own tree ([`SPIRIT_BEAR_TALENTS`]) the Spirit Bear body `bear` learned:
    /// its slot's, which outlive the body.
    pub(crate) fn bear_talents(&self, bear: Entity) -> Option<Talents> {
        self.lone_druid
            .bears
            .iter()
            .find(|slot| slot.bear == Some(bear))
            .map(|slot| slot.talents)
    }

    /// Whether the living Spirit Bear `bear` could learn `slot` of its own tree now: the slot is
    /// free, and its druid's level has reached the level the slot opens at
    /// ([`dotaoss_core::talent_floor`]) by what the bear learned, the druid's own tree aside.
    pub(crate) fn can_learn_bear_talent(&self, bear: Entity, slot: TalentSlot) -> bool {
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

    /// The bear learns `slot` of its own tree, when [`World::can_learn_bear_talent`] allows it:
    /// its slot keeps the talent for every body to come, and the living body wears it now. The
    /// transition a `LearnTalent` order naming the bear's body takes.
    pub(crate) fn learn_bear_talent(&mut self, bear: Entity, slot: TalentSlot) -> bool {
        if !self.can_learn_bear_talent(bear, slot) {
            return false;
        }
        let Some(held) = self
            .lone_druid
            .bears
            .iter_mut()
            .find(|held| held.bear == Some(bear))
        else {
            return false;
        };
        let Some(talents) = held.talents.with(slot) else {
            return false;
        };
        held.talents = talents;
        let learned = held.talents;
        let book = self.abilities.get_mut(bear);
        let worn = book.is_some_and(|book| {
            book.talents = learned;
            book.talent_keys == Some(&SPIRIT_BEAR_TALENTS)
        });
        assert!(worn, "a Spirit Bear body wears its own tree");
        self.ensure_stats(bear);
        true
    }

    /// Boots of Travel 1 refuse a Spirit Bear as a target: it counts as a hero for them, so
    /// only the upgraded boots carry to it.
    pub(crate) fn bear_accepts_scroll_tier(&self, unit: Entity, tier: u8) -> bool {
        self.bear_druid(unit).is_none() || tier >= 2
    }

    /// Whether a Spirit Bear stands farther from its druid than it may attack from.
    pub(crate) fn beyond_attack_leash(&self, unit: Entity) -> bool {
        let Some(&HeroBodyRole::SpiritBear { main, attack_leash }) = self.hero_body_role.get(unit)
        else {
            return false;
        };
        let bonus = if self.spirit_bear_scepter(unit).is_some() {
            SUMMON_DRUID_DATA.value("bonus_attack_leash_range").levels[0].int()
        } else {
            0
        };
        match (self.pos(unit), self.pos(main)) {
            (Some(here), Some(there)) => !here.within(there, rules::units(attack_leash + bonus)),
            _ => false,
        }
    }

    fn spirit_bear_scepter(&self, bear: Entity) -> Option<&ItemStack> {
        self.inventory
            .get(bear)?
            .slots
            .iter()
            .take(rules::INVENTORY_SLOTS)
            .flatten()
            .find(|stack| {
                stack.id == dotaoss_core::SCEPTER_ITEM
                    && stack.mute == 0
                    && !super::gear::item_muted_for_foreign_owner(
                        self.owner.get(bear).copied(),
                        stack,
                    )
            })
    }

    /// Whether `bear` has consumed its own Aghanim's Shard (separate from Lone Druid's Shard).
    pub(crate) fn bear_has_shard(&self, bear: Entity) -> bool {
        self.lone_druid
            .bears
            .iter()
            .any(|slot| slot.bear == Some(bear) && slot.shard)
    }

    /// Toggles Spirit Bear's own Aghanim's Shard (for cheats / demo mode) and syncs Fetch.
    pub(crate) fn toggle_bear_shard(&mut self, bear: Entity) {
        let Some(druid) = self.bear_druid(bear) else {
            return;
        };
        if let Some(slot) = self
            .lone_druid
            .bears
            .iter_mut()
            .find(|slot| slot.bear == Some(bear))
        {
            slot.shard = !slot.shard;
        }
        self.sync_bear_levels(druid, bear);
    }

    pub(crate) fn check_buy_bear_shard(
        &self,
        seat: &Seat,
        bear: Entity,
    ) -> Result<(), RejectReason> {
        let Some(def) = self.catalogue.sold(dotaoss_core::SHARD_ITEM) else {
            return Err(RejectReason::UnknownItem);
        };
        if self.bear_has_shard(bear) {
            return Err(RejectReason::ItemRestricted);
        }
        if seat.gold < def.cost {
            return Err(RejectReason::NotEnoughGold);
        }
        if !self.purchase_in_stock(seat.team, &[dotaoss_core::SHARD_ITEM]) {
            return Err(RejectReason::OutOfStock);
        }
        Ok(())
    }

    pub(crate) fn buy_bear_shard(
        &mut self,
        slot: SlotId,
        bear: Entity,
        events: &mut Vec<Event>,
    ) -> bool {
        let Some(index) = self.seats.iter().position(|s| s.slot == slot) else {
            return false;
        };
        if self.check_buy_bear_shard(&self.seats[index], bear).is_err() {
            return false;
        }
        let Some(cost) = self
            .catalogue
            .sold(dotaoss_core::SHARD_ITEM)
            .map(|d| d.cost)
        else {
            return false;
        };
        let team = self.seats[index].team;
        self.seats[index].spend_gold(cost);
        self.take_from_stock(team, dotaoss_core::SHARD_ITEM);
        if let Some(held) = self
            .lone_druid
            .bears
            .iter_mut()
            .find(|s| s.bear == Some(bear))
        {
            held.shard = true;
        }
        if let Some(druid) = self.bear_druid(bear) {
            self.sync_bear_levels(druid, bear);
        }
        events.push(Event::Fact {
            kind: EventKind::ItemBought {
                slot,
                item: dotaoss_core::SHARD_ITEM,
            },
            visible_to: EventVisibility::OneTeam(team),
            gold_hidden_from: None,
            source_told_to: EventVisibility::Everyone,
        });
        true
    }

    /// Override for ability upgrade grants owned by Spirit Bear rather than the druid's seat.
    pub(crate) fn bear_ability_upgrade_override(
        &self,
        entity: Entity,
        ability: AbilityId,
    ) -> Option<bool> {
        (ability == AbilityId::SPIRIT_BEAR_FETCH).then(|| self.bear_has_shard(entity))
    }

    pub(crate) fn bear_cast_slot_visible(&self, bear: Entity, ability: AbilityId) -> bool {
        match ability {
            id if id == SUMMON_DRUID.id => self.spirit_bear_scepter(bear).is_some(),
            AbilityId::SPIRIT_BEAR_FETCH => self.bear_has_shard(bear),
            _ => true,
        }
    }

    pub(crate) fn druid_spirit_stored(&self, druid: Entity) -> bool {
        self.lone_druid
            .bears
            .iter()
            .any(|slot| slot.druid == druid && slot.stored_since.is_some())
    }

    pub(super) fn try_store_lone_druid(&mut self, druid: Entity) -> bool {
        let Some(bear) = self.spirit_bear_of(druid) else {
            return false;
        };
        let leash = SUMMON_DRUID_DATA.value("attack_leash_range_tooltip").levels[0].int();
        if self.alive(druid)
            || self.druid_spirit_stored(druid)
            || !self
                .pos(druid)
                .zip(self.pos(bear))
                .is_some_and(|(from, at)| from.within(at, rules::units(leash)))
            || self
                .spirit_bear_scepter(bear)
                .is_none_or(|stack| stack.cooldown > 0)
            || self.abilities.get(bear).is_some_and(|book| {
                book.slots
                    .iter()
                    .any(|slot| slot.id == SUMMON_DRUID.id && slot.cooldown > 0)
            })
        {
            return false;
        }
        let Some(pool) = self.health.get_mut(druid) else {
            return false;
        };
        pool.hp = Fixed::ONE;
        if let Some(slot) = self
            .lone_druid
            .bears
            .iter_mut()
            .find(|slot| slot.druid == druid)
        {
            slot.stored_since = Some(self.tick);
        }
        self.clear_displaced_orders(druid);
        self.drop_rapiers_on_death(druid);
        self.on_death_drop_gem(druid);
        let flags = ModFlags::UNDISPELLABLE
            .and(ModFlags::DISABLE_HEALING)
            .and(ModFlags::ZERO_VISION);
        self.apply_ability_stat_mod(
            druid,
            ModifierKind::state(EffectId::LONE_DRUID_STORED_SPIRIT, flags),
            Some(bear),
            SUMMON_DRUID.id,
            None,
        );
        self.refresh_sight();
        true
    }

    fn stored_druid_ready(&self, bear: Entity) -> Option<Entity> {
        self.spirit_bear_scepter(bear)?;
        let slot = self
            .lone_druid
            .bears
            .iter()
            .find(|slot| slot.bear == Some(bear))?;
        let since = slot.stored_since?;
        let lockout =
            dotaoss_core::ticks_of_ms(SUMMON_DRUID_DATA.value("summon_lockout").levels[0].0);
        (self.tick >= since + lockout).then_some(slot.druid)
    }

    pub(super) fn summon_druid_refusal(
        &self,
        bear: Entity,
        ability: AbilityId,
    ) -> Option<RejectReason> {
        (ability == SUMMON_DRUID.id && self.stored_druid_ready(bear).is_none())
            .then_some(RejectReason::Disabled)
    }

    pub(crate) fn cast_summon_lone_druid(&mut self, bear: Entity) -> bool {
        let Some((druid, at)) = self.stored_druid_ready(bear).zip(self.pos(bear)) else {
            return false;
        };
        self.unstore_druid(bear);
        self.place_bear_beside(druid, at);
        let Some(stats) = self.stats.get(druid).copied() else {
            return false;
        };
        if let Some(pool) = self.health.get_mut(druid) {
            let pct = SUMMON_DRUID_DATA.value("summon_health_pct").levels[0].int();
            pool.hp = stats.max_hp.scale_pct(pct);
        }
        if let Some(pool) = self.mana.get_mut(druid) {
            let pct = SUMMON_DRUID_DATA.value("summon_mana_pct").levels[0].int();
            pool.mana = stats.max_mana.scale_pct(pct);
        }
        true
    }

    fn unstore_druid(&mut self, bear: Entity) -> Option<Entity> {
        let slot = self
            .lone_druid
            .bears
            .iter_mut()
            .find(|slot| slot.bear == Some(bear))?;
        slot.stored_since.take()?;
        let druid = slot.druid;
        self.remove_stat_modifiers_where(druid, RemovalReason::Removed, |held| {
            held.kind.effect_id() == EffectId::LONE_DRUID_STORED_SPIRIT
        });
        Some(druid)
    }

    pub(super) fn fall_of_stored_druid(&mut self, bear: Entity) -> Option<Entity> {
        let druid = self.unstore_druid(bear)?;
        if let Some(at) = self.pos(bear) {
            self.place_unit(druid, at, RelocationCause::Forced);
        }
        self.health.get_mut(druid)?.hp = Fixed::ZERO;
        Some(druid)
    }

    fn sync_summon_druid(&mut self, bear: Entity) {
        if self.spirit_bear_scepter(bear).is_some()
            && let Some(book) = self.abilities.get_mut(bear)
            && !book.slots.iter().any(|slot| slot.id == SUMMON_DRUID.id)
        {
            book.slots.push(AbilityState {
                id: SUMMON_DRUID.id,
                level: 1,
                cooldown: 0,
                auto_cast: false,
            });
        }
    }

    /// Summon Spirit Bear: a dead bear is made again with its old bag, a living one is
    /// brought back to the druid at full health and mana.
    pub(crate) fn cast_spirit_bear(&mut self, caster: Entity, _level: usize) -> bool {
        let Some(from) = self.pos(caster).filter(|_| self.alive(caster)) else {
            return false;
        };
        let spot = clamp_to_map(from + Vec2::from_ints(100, 0));
        match self.spirit_bear_of(caster) {
            Some(bear) => {
                self.place_bear_beside(bear, spot);
                self.fill_pools(bear);
            }
            None => {
                if !self.has_bear_room(caster) {
                    return false;
                }
                return self.summon_bear(caster, spot);
            }
        }
        true
    }

    fn has_bear_room(&self, druid: Entity) -> bool {
        self.lone_druid.bears.len() < MAX_BEAR_SLOTS
            || self.lone_druid.bears.iter().any(|slot| slot.druid == druid)
    }

    /// Moves the bear onto clear ground at `spot`; its pools are left to the caller, since
    /// only the resummon refills them, never Return.
    fn place_bear_beside(&mut self, bear: Entity, spot: Vec2) {
        let at = self.resolve_landing_for(bear, spot).at;
        self.clear_displaced_orders(bear);
        self.place_unit(bear, at, RelocationCause::Teleport);
        self.forget_walk(bear);
        self.refresh_sight();
    }

    /// Makes the bear; refuses, leaving nothing behind, when the druid has no seat to own it.
    fn summon_bear(&mut self, druid: Entity, spot: Vec2) -> bool {
        let bear = self.spawn_timed_summon(
            druid,
            AbilityId::SPIRIT_BEAR,
            &SPIRIT_BEAR_UNIT,
            spot,
            0,
            None,
            1,
        );
        let seated = self.set_hero_body_role(
            bear,
            HeroBodyRole::SpiritBear {
                main: druid,
                attack_leash: self.lv_int(
                    druid,
                    &LONE_DRUID_SPIRIT_BEAR_V.bear_attack_leash_range,
                    0,
                ),
            },
        );
        if !seated {
            self.despawn(bear);
            return false;
        }
        let (bag, stashed_at) = self.take_stashed_bag(druid);
        let mut bag = bag.unwrap_or_else(|| Inventory::empty(BAG_SLOTS));
        let waited = self.tick.saturating_sub(stashed_at);
        advance_stashed_bear_bag(&mut bag, waited);
        self.inventory.insert(bear, bag);
        assert!(self.set_inventory_role(bear, InventoryRole::BearWealth));
        let learned = match self.lone_druid.bears.iter_mut().find(|s| s.druid == druid) {
            Some(slot) => {
                slot.bear = Some(bear);
                slot.bag = None;
                slot.talents
            }
            None => {
                self.lone_druid.bears.push(BearSlot {
                    druid,
                    bear: Some(bear),
                    bag: None,
                    stashed_at: 0,
                    talents: Talents::default(),
                    bkb_uses: 0,
                    stored_since: None,
                    shard: false,
                });
                Talents::default()
            }
        };
        self.abilities.insert(bear, bear_book(learned));
        self.level
            .insert(bear, self.level.get(druid).copied().unwrap_or(Level(1)));
        self.sync_bear_levels(druid, bear);
        self.sync_bear_neutral(druid, bear);
        self.sync_summon_druid(bear);
        self.ensure_stats(bear);
        self.fill_pools(bear);
        self.refresh_sight();
        true
    }

    fn take_stashed_bag(&mut self, druid: Entity) -> (Option<Inventory>, u32) {
        self.lone_druid
            .bears
            .iter_mut()
            .find(|slot| slot.druid == druid)
            .map_or((None, 0), |slot| (slot.bag.take(), slot.stashed_at))
    }

    /// The bear's abilities and level follow the druid's.
    fn sync_bear_levels(&mut self, druid: Entity, bear: Entity) {
        let wanted = [
            (
                AbilityId::SPIRIT_BEAR_ENTANGLE,
                self.carried_level(druid, AbilityId::LONE_DRUID_ENTANGLE),
            ),
            (
                AbilityId::SAVAGE_ROAR_BEAR,
                self.carried_level(druid, AbilityId::LONE_DRUID_SAVAGE_ROAR),
            ),
            (
                AbilityId::SPIRIT_BEAR_SPIRIT_LINK,
                self.carried_level(druid, AbilityId::LONE_DRUID_SPIRIT_LINK),
            ),
            (
                AbilityId::SPIRIT_BEAR_FETCH,
                u8::from(self.bear_has_shard(bear)),
            ),
        ];
        let druid_level = self.level.get(druid).copied();
        let learned = self.bear_talents(bear);
        if let Some(book) = self.abilities.get_mut(bear) {
            for (id, level) in wanted {
                if let Some(held) = book.slots.iter_mut().find(|held| held.id == id) {
                    held.level = level;
                }
            }
            debug_assert_eq!(
                Some(book.talents),
                learned,
                "a bear body wears what its slot learned"
            );
        }
        let had = self.level.get(bear).copied();
        if let Some(level) = druid_level.filter(|&level| Some(level) != had) {
            self.level.insert(bear, level);
            self.ensure_stats(bear);
        }
    }

    /// A fallen Spirit Bear's bag goes to its druid's keeping, once its Rapier and Gem have
    /// dropped where it fell, and the druid feels the backlash.
    pub(crate) fn settle_bear_fall(&mut self, unit: Entity) {
        let Some(at) = self
            .lone_druid
            .bears
            .iter()
            .position(|slot| slot.bear == Some(unit))
        else {
            return;
        };
        let bag = self.inventory.remove(unit);
        let druid = self.lone_druid.bears[at].druid;
        let slot = &mut self.lone_druid.bears[at];
        slot.bear = None;
        slot.bag = bag;
        slot.stashed_at = self.tick;
        self.lone_druid.hurt.retain(|mark| mark.bear != unit);
        self.end_bear_fetch_for(unit, false);
        self.backlash(druid);
    }

    fn backlash(&mut self, druid: Entity) {
        let pct = self.lv_int(druid, &LONE_DRUID_SPIRIT_BEAR_V.backlash_damage, 0);
        let Some(max_hp) = self.stats.get(druid).map(|stats| stats.max_hp) else {
            return;
        };
        if !self.alive(druid) {
            return;
        }
        let amount = max_hp.scale_pct(pct).to_int();
        let cause = Some(Inflictor::Ability(AbilityId::SPIRIT_BEAR));
        self.push_hit(None, druid, amount, DamageKind::Pure, cause);
    }

    /// The net worth of what dead bears keep for their druids' seats.
    pub(crate) fn stashed_bags(&self) -> impl Iterator<Item = &Inventory> {
        self.lone_druid
            .bears
            .iter()
            .filter_map(|slot| slot.bag.as_ref())
    }

    /// Return: refused while an enemy hero hurt the bear in the last three seconds.
    pub(crate) fn begin_bear_return(&mut self, bear: Entity, _target: Target) -> bool {
        self.bear_druid(bear).is_some() && !self.bear_recently_hurt(bear)
    }

    pub(crate) fn bear_return_holds(&mut self, bear: Entity, _target: Target) -> bool {
        self.alive(bear) && !self.bear_recently_hurt(bear)
    }

    pub(crate) fn bear_returns(&mut self, bear: Entity, _target: Target) {
        let spot = self
            .bear_druid(bear)
            .filter(|&druid| self.alive(druid))
            .and_then(|druid| self.pos(druid))
            .map(clamp_to_map);
        if let Some(spot) = spot.filter(|_| self.alive(bear)) {
            self.place_bear_beside(bear, spot);
        }
    }

    fn bear_recently_hurt(&self, bear: Entity) -> bool {
        self.lone_druid
            .hurt
            .iter()
            .any(|mark| mark.bear == bear && mark.until > self.tick)
    }

    /// Settles what the landed blows mean to a druid and his bear: stacks, shared lifesteal,
    /// Demolish, and the marks that lock Return.
    pub(crate) fn settle_lone_druid_blows(&mut self, felt: &[Landed]) {
        for blow in felt {
            let Some(source) = blow.source else { continue };
            self.mark_bear_hurt(source, blow);
            if !blow.attack || blow.amount <= 0 {
                continue;
            }
            let Some(druid) = self
                .bear_druid(source)
                .or_else(|| self.druid_of_bear(source))
            else {
                continue;
            };
            self.share_spirit_link(druid, source, blow);
            self.demolish(source, blow);
            self.apply_claws(druid, source, blow.target);
        }
    }

    /// `unit` itself, when it is a druid who has a bear or has Entangle.
    fn druid_of_bear(&self, unit: Entity) -> Option<Entity> {
        let has_bear = self.lone_druid.bears.iter().any(|slot| slot.druid == unit);
        (has_bear || self.carried_level(unit, AbilityId::LONE_DRUID_ENTANGLE) > 0).then_some(unit)
    }

    fn mark_bear_hurt(&mut self, source: Entity, blow: &Landed) {
        if blow.amount <= 0
            || self.bear_druid(blow.target).is_none()
            || !self.is_non_illusion_hero(source)
            || self.team.get(source) == self.team.get(blow.target)
        {
            return;
        }
        let until = self.tick + RETURN_LOCKOUT_TICKS;
        let bear = blow.target;
        match self
            .lone_druid
            .hurt
            .iter_mut()
            .find(|mark| mark.bear == bear)
        {
            Some(mark) => mark.until = until,
            None => self.lone_druid.hurt.push(BearHurt { bear, until }),
        }
    }

    /// Spirit Link: the share of an attack's damage the body steals heals the other body.
    fn share_spirit_link(&mut self, druid: Entity, source: Entity, blow: &Landed) {
        let level = self.carried_level(druid, AbilityId::LONE_DRUID_SPIRIT_LINK);
        let Some(partner) = self.link_partner(druid, source) else {
            return;
        };
        let lifesteals = self
            .attack_lifesteal_factor(source, blow.target, blow.dealt)
            .is_some();
        if level == 0 || self.broken(source) || !lifesteals || !self.foes(source, blow.target) {
            return;
        }
        let at = usize::from(level - 1);
        let pct = self.lv_int(druid, &LONE_DRUID_SPIRIT_LINK_V.lifesteal_percent, at);
        let penalty = self.lv_int(druid, &LONE_DRUID_SPIRIT_LINK_V.creep_lifesteal_penalty, at);
        let pct = if self.kind.get(blow.target) == Some(&UnitKind::Hero) {
            pct
        } else {
            pct * (100 - penalty) / 100
        };
        let healed = blow.stolen.max(0) * pct / 100;
        if healed > 0 {
            self.mend(source, partner, healed);
        }
    }

    /// The other body of the link, when it is alive.
    fn link_partner(&self, druid: Entity, source: Entity) -> Option<Entity> {
        let partner = if source == druid {
            self.spirit_bear_of(druid)?
        } else {
            druid
        };
        self.alive(partner).then_some(partner)
    }

    /// Demolish: the bear's attacks deal more to buildings and, with its talent, to entangled
    /// units, each by the bear's own talents.
    fn demolish(&mut self, source: Entity, blow: &Landed) {
        if self.bear_druid(source).is_none() || self.broken(source) {
            return;
        }
        let bonus = if self.structure(blow.target) {
            &LONE_DRUID_SPIRIT_BEAR_DEMOLISH_BONUS
        } else if self.wears_effect(blow.target, EffectId::LONE_DRUID_ENTANGLED) {
            &LONE_DRUID_SPIRIT_BEAR_ENTANGLED_BONUS
        } else {
            return;
        };
        let pct = self.lv_int(source, bonus, 0);
        if pct == 0 {
            return;
        }
        let extra = blow.dealt * pct / 100;
        let cause = Some(Inflictor::Ability(AbilityId::SPIRIT_BEAR_DEMOLISH));
        self.push_hit(
            Some(source),
            blow.target,
            extra,
            DamageKind::Physical,
            cause,
        );
    }

    /// One attack's stack. The druid stacks only while Entangle empowers him; the bear
    /// always does. Only heroes and Roshan gain stacks from attacks.
    fn apply_claws(&mut self, druid: Entity, source: Entity, target: Entity) {
        let empowered =
            source != druid || self.wears_effect(source, EffectId::LONE_DRUID_ENTANGLE_BUFF);
        // The bear's claws are the druid's Entangle rank and are breakable.
        let silenced_claws = source != druid
            && (self.carried_level(druid, AbilityId::LONE_DRUID_ENTANGLE) == 0
                || self.broken(source));
        if !empowered
            || silenced_claws
            || !self.stacks_from_attacks(target)
            || !self.foes(source, target)
        {
            return;
        }
        self.add_entangle_stacks(druid, source, target, 1);
    }

    fn stacks_from_attacks(&self, target: Entity) -> bool {
        self.is_non_illusion_hero(target)
            || self.bear_druid(target).is_some()
            || self.kind.get(target) == Some(&UnitKind::Roshan)
    }

    /// Puts `count` stacks on `target`; a full set roots it. A unit already rooted gains none
    /// unless the Scepter lifts the protection.
    fn add_entangle_stacks(&mut self, druid: Entity, source: Entity, target: Entity, count: i32) {
        let level = usize::from(
            self.carried_level(druid, AbilityId::LONE_DRUID_ENTANGLE)
                .saturating_sub(1),
        );
        let data = &LONE_DRUID_ENTANGLE_V;
        let protected = self.lv_int(druid, &data.nostack_protection, level) > 0;
        if protected && self.wears_effect(target, EffectId::LONE_DRUID_ENTANGLED) {
            return;
        }
        let required = self.lv_int(druid, &data.hits_required, level).max(1);
        let expires_at = self.tick + self.lv_ticks(druid, &data.counter_duration, level);
        let held = self
            .lone_druid
            .counters
            .iter()
            .position(|counter| counter.target == target);
        let before = held.map_or(0, |at| i32::from(self.lone_druid.counters[at].stacks));
        let stacks = (before + count).min(required);
        if stacks >= required {
            if let Some(at) = held {
                self.lone_druid.counters.swap_remove(at);
            }
            self.entangle(druid, source, target, level);
            return;
        }
        let counter = EntangleCounter {
            target,
            stacks: u8::try_from(stacks).unwrap_or(u8::MAX),
            expires_at,
        };
        match held {
            Some(at) => self.lone_druid.counters[at] = counter,
            None if self.lone_druid.counters.len() < MAX_ENTANGLE_COUNTERS => {
                self.lone_druid.counters.push(counter);
            }
            None => {}
        }
    }

    /// Roots `target` and burns it for the duration: the script's damage is per second.
    fn entangle(&mut self, druid: Entity, source: Entity, target: Entity, level: usize) {
        let data = &LONE_DRUID_ENTANGLE_V;
        let duration = self.lv_ticks(druid, &data.entangle_duration, level);
        let per_second = self.lv_int(druid, &data.damage, level);
        let beat = per_second * ROOT_BEAT_TICKS as i32 / rules::TICKS_PER_SECOND as i32;
        let kind = ModifierKind::periodic(
            EffectId::LONE_DRUID_ENTANGLED,
            ROOT_BEAT_TICKS as u16,
            beat,
            DamageKind::Magical,
            false,
            true,
            self.tick,
            dotaoss_core::PeriodicStats::ZERO,
            // Rooted and revealed, as Ensnare and Entangling Claws are (Naga Siren, Treant).
            ModFlags::REVEALED,
        );
        let ability = if source == druid {
            AbilityId::LONE_DRUID_ENTANGLE
        } else {
            AbilityId::SPIRIT_BEAR_ENTANGLE
        };
        self.apply_ability_stat_mod(target, kind, Some(source), ability, Some(duration));
    }

    /// Entangle's active: stacks on the enemies in the area and the druid's empowered attacks.
    pub(crate) fn cast_entangle(&mut self, caster: Entity, level: usize, target: Target) -> bool {
        let Some((_, to, _)) =
            self.validate_point_cast(caster, AbilityId::LONE_DRUID_ENTANGLE, target, None)
        else {
            return false;
        };
        let data = &LONE_DRUID_ENTANGLE_V;
        let radius = self.lv_int(caster, &data.active_radius, level);
        let on_heroes = if self.has_scepter(caster) {
            self.lv_int(caster, &data.hits_required, level)
        } else {
            self.lv_int(caster, &data.hits_incremented_on_active, level)
        };
        let required = self.lv_int(caster, &data.hits_required, level);
        let Some(query) = self.ability_area(
            caster,
            AbilityId::LONE_DRUID_ENTANGLE,
            to,
            Radius::aoe(radius),
        ) else {
            return false;
        };
        for enemy in self.area_targets(query) {
            let stacks = if self.stacks_from_attacks(enemy) {
                on_heroes
            } else {
                required
            };
            self.add_entangle_stacks(caster, caster, enemy, stacks);
        }
        let ticks = self.lv_ticks(caster, &data.lone_druid_buff_duration, level);
        self.empower_with_entangle(caster, ticks);
        true
    }

    fn empower_with_entangle(&mut self, caster: Entity, ticks: u32) {
        let buff = ModifierKind::state(EffectId::LONE_DRUID_ENTANGLE_BUFF, ModFlags::NONE);
        self.apply_ability_mod(
            caster,
            buff,
            Some(caster),
            AbilityId::LONE_DRUID_ENTANGLE,
            Some(ticks),
        );
    }

    /// Savage Roar: enemy player units around the caster run for their fountain, `bonus_speed`
    /// percent faster (6997: "%ENEMY MOVEMENT SPEED BONUS"; the allied speed is the Shard's).
    pub(crate) fn cast_savage_roar(&mut self, caster: Entity, level: usize) -> bool {
        if !self.roar(caster, caster, &DRUID_ROAR, level) {
            return false;
        }
        if let Some(bear) = self.spirit_bear_of(caster) {
            self.roar(caster, bear, &BEAR_ROAR, level);
        }
        self.apply_savage_roar_shard(caster, level);
        true
    }

    /// The bear's Savage Roar, around the bear, at the druid's rank.
    pub(crate) fn cast_savage_roar_bear(&mut self, bear: Entity, level: usize) -> bool {
        let Some(druid) = self.bear_druid(bear) else {
            return false;
        };
        if !self.roar(druid, bear, &BEAR_ROAR, level) {
            return false;
        }
        self.roar(druid, druid, &DRUID_ROAR, level);
        self.apply_savage_roar_shard(druid, level);
        true
    }

    /// Aghanim's Shard Savage Roar: applies a Basic Dispel to Lone Druid (and Spirit Bear) and
    /// grants allies within `shard_radius` bonus movement speed and attack speed.
    fn apply_savage_roar_shard(&mut self, druid: Entity, level: usize) {
        let v = &LONE_DRUID_SAVAGE_ROAR_V;
        let dur = self.lv_ticks(druid, &v.shard_duration, level);
        if dur == 0 {
            return;
        }
        self.dispel(
            druid,
            crate::game::Dispel::Debuffs,
            crate::game::DispelPower::Basic,
        );
        if let Some(bear) = self.spirit_bear_of(druid) {
            self.dispel(
                bear,
                crate::game::Dispel::Debuffs,
                crate::game::DispelPower::Basic,
            );
        }
        let radius = self.lv_int(druid, &v.shard_radius, level);
        let buff = ModifierKind::stat_mod(
            EffectId::LONE_DRUID_SAVAGE_ROAR_FEAR,
            self.savage_roar_stat(druid, SavageRoarForm::ShardHaste, level),
            ModFlags::NONE,
        );
        let mut centers = Vec::new();
        if let Some(pos) = self.pos(druid).filter(|_| self.alive(druid)) {
            centers.push(pos);
        }
        if let Some(bear) = self.spirit_bear_of(druid)
            && let Some(pos) = self.pos(bear)
        {
            centers.push(pos);
        }
        let mut buffed = Vec::new();
        for center in centers {
            for ally in self.allies_in_radius(druid, center, radius, true) {
                if !buffed.contains(&ally) {
                    buffed.push(ally);
                }
            }
        }
        for ally in buffed {
            self.apply_ability_stat_mod(
                ally,
                buff,
                Some(druid),
                AbilityId::LONE_DRUID_SAVAGE_ROAR,
                Some(dur),
            );
        }
        self.ensure_stats(druid);
    }

    fn roar(&mut self, druid: Entity, roarer: Entity, values: &Roar, level: usize) -> bool {
        let Some(center) = self.pos(roarer).filter(|_| self.alive(roarer)) else {
            return false;
        };
        let radius = self.lv_int(druid, values.radius, level);
        let fear = self.lv_ticks(druid, values.duration, level);
        let speed = self.savage_roar_stat(druid, values.fear, level);
        let Some(query) =
            self.enemy_area_query(roarer, center, crate::game::Radius::aoe(radius), false)
        else {
            return false;
        };
        for enemy in self.area_targets(query) {
            if self.owner_seat_of(enemy).is_some() {
                self.fear_toward_fountain(druid, enemy, speed, fear);
            }
        }
        true
    }

    /// What Savage Roar of the `form` gives, at `level`, with the talents `druid` holds.
    fn savage_roar_stat(&self, druid: Entity, form: SavageRoarForm, level: usize) -> StatDelta {
        let values = self.caster_values(druid);
        let laying = Laying::new(level, &values).with_form(form);
        Self::effect_stat(EffectId::LONE_DRUID_SAVAGE_ROAR_FEAR, &laying).delta
    }

    /// The feared flee with increased movement speed (`modifier_lone_druid_savage_roar`).
    fn fear_toward_fountain(
        &mut self,
        roarer: Entity,
        enemy: Entity,
        speed: StatDelta,
        ticks: u32,
    ) {
        let kind = ModifierKind::stat_mod(
            EffectId::LONE_DRUID_SAVAGE_ROAR_FEAR,
            speed,
            ModFlags::FEARED,
        );
        self.apply_ability_stat_mod(
            enemy,
            kind,
            Some(roarer),
            AbilityId::LONE_DRUID_SAVAGE_ROAR,
            Some(ticks),
        );
    }

    /// Savage Roar's cooldown is shared by the druid and his bear: the body that did not cast
    /// waits as long as the one that did.
    pub(crate) fn share_savage_roar_cooldown(
        &mut self,
        caster: Entity,
        ability: AbilityId,
        cooldown: u32,
    ) {
        let (partner, twin) = match ability {
            AbilityId::LONE_DRUID_SAVAGE_ROAR => {
                (self.spirit_bear_of(caster), AbilityId::SAVAGE_ROAR_BEAR)
            }
            AbilityId::SAVAGE_ROAR_BEAR => {
                (self.bear_druid(caster), AbilityId::LONE_DRUID_SAVAGE_ROAR)
            }
            _ => return,
        };
        let book = partner.and_then(|partner| self.abilities.get_mut(partner));
        if let Some(held) = book.and_then(|book| book.slots.iter_mut().find(|h| h.id == twin)) {
            held.cooldown = cooldown;
        }
    }

    /// True Form: after the transformation the druid fights in melee for the duration.
    pub(crate) fn cast_true_form(&mut self, caster: Entity, level: usize) -> bool {
        if !self.alive(caster)
            || self.wears_effect(caster, EffectId::LONE_DRUID_TRUE_FORM)
            || self.lone_druid.forms.len() >= MAX_TRUE_FORMS
        {
            return false;
        }
        let data = &LONE_DRUID_TRUE_FORM_V;
        let changes_at = self.tick + self.lv_ticks(caster, &data.transformation_time, level);
        let ends_at = changes_at + self.lv_ticks(caster, &data.duration, level);
        self.lone_druid.forms.push(TrueFormRun {
            druid: caster,
            level: u8::try_from(level).unwrap_or(0),
            changes_at,
            ends_at,
            added_hp: None,
        });
        self.apply_ability_stat_mod(
            caster,
            ModifierKind::Control {
                control: dotaoss_core::Control::Stun,
                effect: EffectId::LONE_DRUID_TRUE_FORM,
            },
            Some(caster),
            AbilityId::LONE_DRUID_TRUE_FORM,
            Some(ends_at - self.tick),
        );
        true
    }

    fn change_into_true_form(&mut self, run: TrueFormRun) -> i32 {
        let druid = run.druid;
        let level = usize::from(run.level);
        let effect = EffectId::LONE_DRUID_TRUE_FORM;
        let stat = self.laid_stat(effect, druid, level);
        let form = crate::game::Modifier::from_delta(
            ModifierKind::stat_mod(effect, stat.delta, ModFlags::NONE),
            Some(druid),
            Some(Inflictor::Ability(AbilityId::LONE_DRUID_TRUE_FORM)),
            Some(run.ends_at.saturating_sub(self.tick)),
        )
        .with_extra(crate::game::ModifierExtra {
            slow_resist_bp: i16::try_from(stat.slow_resist_bp).unwrap_or(0),
            ..Default::default()
        });
        self.remove_modifiers_where(druid, RemovalReason::Replaced, |held| {
            held.kind.effect_id() == effect
        });
        self.put_modifier(druid, form);
        let hp = self.lv_int(druid, &LONE_DRUID_TRUE_FORM_V.bonus_hp, level);
        self.change_form_health(druid, hp);
        hp
    }

    // True Form grants the full increase once. Losing the form only caps current health
    // at the new maximum, even when the druid is missing health.
    fn change_form_health(&mut self, druid: Entity, delta: i32) {
        let current = self.health.get(druid).map_or(Fixed::ZERO, |pool| pool.hp);
        let bonus = self.stat_bonus.get_or_insert_with(druid, Default::default);
        bonus.max_hp = bonus.max_hp.saturating_add(delta);
        self.ensure_stats(druid);
        if current > Fixed::ZERO
            && let Some((pool, stats)) = self.health.get_mut(druid).zip(self.stats.get(druid))
        {
            pool.hp = (current + Fixed::from_int(delta.max(0))).min(stats.max_hp);
        }
    }

    fn end_true_form(&mut self, index: usize) {
        let run = self.lone_druid.forms.swap_remove(index);
        if !self.entities.contains(run.druid) {
            return;
        }
        self.remove_modifiers_where(run.druid, RemovalReason::Removed, |held| {
            held.kind.effect_id() == EffectId::LONE_DRUID_TRUE_FORM
        });
        if let Some(hp) = run.added_hp {
            self.change_form_health(run.druid, -hp);
        }
    }

    /// Drops the druid's kit when he is reset or leaves the match: True Form ends and gives its
    /// health back, and his bear's slot goes with its bag, carried or stashed by a dead bear
    /// (the bear's body is retired with the druid's), with every counter and mark on either.
    pub(crate) fn teardown_lone_druid(&mut self, druid: Entity) {
        if let Some(index) = self
            .lone_druid
            .forms
            .iter()
            .position(|run| run.druid == druid)
        {
            self.end_true_form(index);
        }
        let state = &mut self.lone_druid;
        let bears: Vec<Entity> = state
            .bears
            .iter()
            .filter(|slot| slot.druid == druid)
            .filter_map(|slot| slot.bear)
            .collect();
        state.bears.retain(|slot| slot.druid != druid);
        state.counters.retain(|counter| counter.target != druid);
        state
            .hurt
            .retain(|mark| mark.bear != druid && !bears.contains(&mark.bear));
        for bear in bears {
            self.end_bear_fetch_for(bear, false);
        }
        self.end_bear_fetch_for(druid, false);
    }

    /// Spirit Bear's Aghanim's Shard active: roots and drags an enemy (dealing 5 ticks of
    /// Magical damage and issuing an attack order on normal expiry), roots and drags an ally
    /// without damage, or grabs and carries a rune toward Lone Druid.
    pub(crate) fn cast_spirit_bear_fetch(
        &mut self,
        bear: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Some(druid) = self.bear_druid(bear) else {
            return false;
        };
        if !self.bear_has_shard(bear) || !self.alive(bear) {
            return false;
        }
        let Some(bear_pos) = self.pos(bear) else {
            return false;
        };
        let duration = self
            .lv_ticks(bear, &LONE_DRUID_SPIRIT_BEAR_FETCH_V.duration, level)
            .max(1);
        let drag_distance = self.lv_int(bear, &LONE_DRUID_SPIRIT_BEAR_FETCH_V.drag_distance, level);
        let break_distance =
            self.lv_int(bear, &LONE_DRUID_SPIRIT_BEAR_FETCH_V.break_distance, level);

        if let Some(rune) = self.fetch_rune_target(bear, target) {
            self.end_bear_fetch_for(bear, false);
            if let Some(held) = self.rune.get_mut(rune) {
                held.away = true;
            }
            self.apply_ability_mod(
                bear,
                ModifierKind::state(EffectId::SPIRIT_BEAR_FETCH_SELF, ModFlags::NONE),
                Some(bear),
                AbilityId::SPIRIT_BEAR_FETCH,
                Some(duration),
            );
            if self.lone_druid.fetches.len() < MAX_BEAR_SLOTS {
                self.lone_druid.fetches.push(BearFetch {
                    bear,
                    druid,
                    target: rune,
                    is_rune: true,
                    is_enemy: false,
                    ends_at: self.tick.saturating_add(duration),
                    next_damage_at: u32::MAX,
                    tick_interval: 0,
                    ticks_left: 0,
                    damage_per_tick: 0,
                    damage_amp_bp: 0,
                    drag_distance,
                    break_distance,
                    bear_prev: bear_pos,
                });
            }
            return true;
        }

        let Some(cast) =
            self.validate_unit_cast(bear, AbilityId::SPIRIT_BEAR_FETCH, target, None, false)
        else {
            return false;
        };
        if cast.target == bear
            || cast.target == druid
            || self
                .kind
                .get(cast.target)
                .is_some_and(|&k| matches!(k, UnitKind::Roshan | UnitKind::Tormentor))
        {
            return false;
        }
        let is_enemy = self.team.get(cast.target) != Some(&cast.side);
        self.end_bear_fetch_for(bear, false);
        self.apply_ability_mod(
            bear,
            ModifierKind::state(EffectId::SPIRIT_BEAR_FETCH_SELF, ModFlags::NONE),
            Some(bear),
            AbilityId::SPIRIT_BEAR_FETCH,
            Some(duration),
        );
        if is_enemy && self.blocks_instant_effect(cast.target, false) {
            return true;
        }
        self.apply_ability_mod(
            cast.target,
            ModifierKind::state(EffectId::SPIRIT_BEAR_FETCH, ModFlags::NONE),
            Some(bear),
            AbilityId::SPIRIT_BEAR_FETCH,
            Some(duration),
        );

        let tick_interval = self
            .lv_ticks(bear, &LONE_DRUID_SPIRIT_BEAR_FETCH_V.tick_rate, level)
            .max(1);
        let (ticks_left, damage_per_tick, damage_amp_bp, next_damage_at) = if is_enemy {
            let total_damage = self.lv_int(bear, &LONE_DRUID_SPIRIT_BEAR_FETCH_V.damage, level);
            let total_ticks = (duration / tick_interval).max(1);
            let per_tick = total_damage / total_ticks as i32;
            let amp_bp = self.outgoing_spell_amp_bp(Some(bear), DamageKind::Magical);
            // Dota 7.42a deals the first tick immediately on cast landing (5 ticks: 0, 0.5, 1, 1.5, 2s).
            self.push_spell_hit(
                Some(bear),
                AbilityId::SPIRIT_BEAR_FETCH,
                cast.target,
                per_tick,
                DamageKind::Magical,
                amp_bp,
            );
            (
                u8::try_from(total_ticks.saturating_sub(1)).unwrap_or(0),
                per_tick,
                amp_bp,
                self.tick.saturating_add(tick_interval),
            )
        } else {
            (0, 0, 0, u32::MAX)
        };
        if self.lone_druid.fetches.len() < MAX_BEAR_SLOTS {
            self.lone_druid.fetches.push(BearFetch {
                bear,
                druid,
                target: cast.target,
                is_rune: false,
                is_enemy,
                ends_at: self.tick.saturating_add(duration),
                next_damage_at,
                tick_interval,
                ticks_left,
                damage_per_tick,
                damage_amp_bp,
                drag_distance,
                break_distance,
                bear_prev: bear_pos,
            });
        }
        true
    }

    fn fetch_rune_target(&self, bear: Entity, target: Target) -> Option<Entity> {
        let Target::Unit(id) = target else {
            return None;
        };
        let rune = self.of_wire(id)?;
        let side = *self.team.get(bear)?;
        let range = self.ability_cast_range(
            bear,
            AbilityId::SPIRIT_BEAR_FETCH,
            self.carried_level(bear, AbilityId::SPIRIT_BEAR_FETCH),
            false,
        );
        (self.rune.contains(rune)
            && self.shows(side, rune)
            && !self.rune_is_dragged(rune)
            && self.within_reach(
                bear,
                rune,
                rules::units(self.reach_of(bear, range) + rules::CAST_RANGE_MOTION_BUFFER),
            ))
        .then_some(rune)
    }

    /// Destination Lone Druid's position while Spirit Bear holds Fetch's self-modifier.
    pub(crate) fn fetch_destination(&self, bear: Entity) -> Option<Vec2> {
        if let Some(fetch) = self
            .lone_druid
            .fetches
            .iter()
            .find(|f| f.bear == bear && self.fetch_holds(f))
        {
            return self.pos(fetch.druid);
        }
        if self.wears_effect(bear, EffectId::SPIRIT_BEAR_FETCH_SELF) {
            return self.bear_druid(bear).and_then(|druid| self.pos(druid));
        }
        None
    }

    fn fetch_holds(&self, fetch: &BearFetch) -> bool {
        if !self.alive(fetch.bear)
            || !self.wears_effect(fetch.bear, EffectId::SPIRIT_BEAR_FETCH_SELF)
        {
            return false;
        }
        if fetch.is_rune {
            return self.entities.contains(fetch.target) && self.rune.contains(fetch.target);
        }
        self.alive(fetch.target)
            && self.modifiers.get(fetch.target).is_some_and(|mods| {
                mods.active().any(|held| {
                    held.kind.effect_id() == EffectId::SPIRIT_BEAR_FETCH
                        && held.source == Some(fetch.bear)
                })
            })
    }

    /// Constrains each fetched unit or rune to stay within `drag_distance` behind Spirit Bear.
    pub(crate) fn constrain_fetch_positions(&mut self) {
        for index in 0..self.lone_druid.fetches.len() {
            let fetch = self.lone_druid.fetches[index];
            let Some(bear_pos) = self.pos(fetch.bear) else {
                continue;
            };
            if !self.fetch_holds(&fetch)
                || !bear_pos.within(fetch.bear_prev, rules::units(fetch.break_distance))
            {
                continue;
            }
            let Some(target_pos) = self.pos(fetch.target) else {
                continue;
            };
            if !target_pos.within(bear_pos, rules::units(fetch.break_distance)) {
                continue;
            }
            let drag = rules::units(fetch.drag_distance);
            if !target_pos.within(bear_pos, drag) {
                let desired = clamp_to_map(move_towards(bear_pos, target_pos, drag));
                if fetch.is_rune {
                    if let Some(transform) = self.transform.get_mut(fetch.target) {
                        transform.step_to(desired);
                    }
                } else {
                    self.move_pushed_unit(fetch.target, desired);
                    self.forget_walk(fetch.target);
                }
            }
            self.lone_druid.fetches[index].bear_prev = bear_pos;
        }
    }

    fn end_bear_fetch_for(&mut self, unit: Entity, normal_expiry: bool) {
        let mut ended = Vec::new();
        self.lone_druid.fetches.retain(|fetch| {
            if fetch.bear == unit || fetch.target == unit || fetch.druid == unit {
                ended.push(*fetch);
                false
            } else {
                true
            }
        });
        for fetch in ended {
            self.finish_bear_fetch(fetch, normal_expiry);
        }
    }

    fn finish_bear_fetch(&mut self, fetch: BearFetch, normal_expiry: bool) {
        if self.entities.contains(fetch.bear) {
            self.remove_modifiers_where(fetch.bear, RemovalReason::Removed, |held| {
                held.kind.effect_id() == EffectId::SPIRIT_BEAR_FETCH_SELF
            });
        }
        if fetch.is_rune {
            if let Some(rune) = self.rune.get_mut(fetch.target) {
                rune.away = false;
            }
        } else if self.entities.contains(fetch.target) {
            self.remove_modifiers_where(fetch.target, RemovalReason::Removed, |held| {
                held.kind.effect_id() == EffectId::SPIRIT_BEAR_FETCH
                    && held.source == Some(fetch.bear)
            });
        }
        if normal_expiry
            && fetch.is_enemy
            && !fetch.is_rune
            && self.alive(fetch.bear)
            && self.alive(fetch.target)
            && let Some(tpos) = self.pos(fetch.target)
        {
            self.set_order(
                fetch.bear,
                UnitOrder::Attack {
                    target: fetch.target,
                    last_seen: tpos,
                },
            );
            self.set_target(fetch.bear, fetch.target);
        }
    }

    fn tick_bear_fetches(&mut self) {
        for index in (0..self.lone_druid.fetches.len()).rev() {
            let fetch = self.lone_druid.fetches[index];
            if self.tick >= fetch.ends_at {
                let ended = self.lone_druid.fetches.swap_remove(index);
                self.finish_bear_fetch(ended, true);
                continue;
            }
            let broken_dist =
                self.pos(fetch.bear)
                    .zip(self.pos(fetch.target))
                    .is_none_or(|(bp, tp)| {
                        !bp.within(tp, rules::units(fetch.break_distance))
                            || !bp.within(fetch.bear_prev, rules::units(fetch.break_distance))
                    });
            if !self.fetch_holds(&fetch) || broken_dist {
                let ended = self.lone_druid.fetches.swap_remove(index);
                self.finish_bear_fetch(ended, false);
                continue;
            }
            if fetch.is_enemy && fetch.ticks_left > 0 && self.tick >= fetch.next_damage_at {
                self.push_spell_hit(
                    Some(fetch.bear),
                    AbilityId::SPIRIT_BEAR_FETCH,
                    fetch.target,
                    fetch.damage_per_tick,
                    DamageKind::Magical,
                    fetch.damage_amp_bp,
                );
                let slot = &mut self.lone_druid.fetches[index];
                slot.ticks_left -= 1;
                slot.next_damage_at = slot.next_damage_at.saturating_add(slot.tick_interval);
            }
        }
    }

    /// Per-tick pass: expires stacks and marks, follows the druid's levels and Spirit Link,
    /// and runs True Form.
    #[inline(never)]
    pub(crate) fn tick_lone_druid(&mut self) {
        let now = self.tick;
        self.prune_lone_druid_state(now);
        for at in 0..self.lone_druid.bears.len() {
            let (druid, bear) = {
                let slot = &self.lone_druid.bears[at];
                (slot.druid, slot.bear)
            };
            self.sync_bear_pair(druid, bear.filter(|&bear| self.alive(bear)));
        }
        self.tick_true_forms();
        self.tick_bear_fetches();
    }

    /// Drops what refers to bodies that are gone: a druid that left the match takes his
    /// bear's identity and bag with him.
    fn prune_lone_druid_state(&mut self, now: u32) {
        let entities = &self.entities;
        let state = &mut self.lone_druid;
        state
            .counters
            .retain(|c| c.expires_at > now && entities.contains(c.target));
        state
            .hurt
            .retain(|mark| mark.until > now && entities.contains(mark.bear));
        // A bear body that vanished without a death settled was torn down with its druid's
        // reset, taking its bag with it; a slot with no body, bag or talent is nothing.
        state.bears.retain_mut(|slot| {
            if slot.bear.is_some_and(|bear| !entities.contains(bear)) {
                slot.bear = None;
            }
            entities.contains(slot.druid) && slot.holds_anything()
        });
    }

    fn sync_bear_pair(&mut self, druid: Entity, bear: Option<Entity>) {
        if let Some(bear) = bear {
            self.sync_bear_levels(druid, bear);
            self.sync_bear_neutral(druid, bear);
            self.sync_summon_druid(bear);
        }
        let level = self.carried_level(druid, AbilityId::LONE_DRUID_SPIRIT_LINK);
        let linked = bear.is_some() && self.alive(druid) && !self.broken(druid);
        let at = usize::from(level.max(1) - 1);
        let link = (linked && level > 0).then_some(at);
        self.sync_link_speed(druid, druid, SpiritLinkForm::Druid, link);
        if let Some(bear) = bear {
            self.sync_link_speed(bear, druid, SpiritLinkForm::Bear, link);
        }
    }

    fn sync_bear_neutral(&mut self, druid: Entity, bear: Entity) {
        let equipped = self.inventory.get(druid).and_then(|bag| bag.neutral);
        let Some(prev) = self.inventory.get(bear).map(|bag| bag.neutral) else {
            return;
        };
        let items = |slot: crate::game::NeutralSlot| {
            (
                slot.artifact.id,
                slot.artifact.level,
                slot.enchantment.id,
                slot.enchantment.level,
                slot.tier,
            )
        };
        if prev.map(items) == equipped.map(items) {
            return;
        }
        if let Some(bag) = self.inventory.get_mut(bear) {
            let tick = self.tick;
            bag.neutral = equipped.map(|mut slot| {
                let copy = |item: ItemStack, existing: Option<ItemStack>| {
                    if let Some(mut held) = existing
                        && held.id == item.id
                    {
                        held.level = item.level;
                        return held;
                    }
                    let mut fresh = ItemStack::granted(item.id, item.owner, tick, item.charges);
                    fresh.level = item.level;
                    fresh
                };
                slot.artifact = copy(slot.artifact, prev.map(|p| p.artifact));
                slot.enchantment = copy(slot.enchantment, prev.map(|p| p.enchantment));
                slot
            });
        }
        self.ensure_stats(bear);
    }

    /// Gives `unit` the haste of Spirit Link at the rank `link` names, or none, with the talents
    /// `druid` holds.
    fn sync_link_speed(
        &mut self,
        unit: Entity,
        druid: Entity,
        form: SpiritLinkForm,
        link: Option<usize>,
    ) {
        let speed = link.map_or(StatDelta::ZERO, |rank| {
            let values = self.caster_values(druid);
            let laying = Laying::new(rank, &values).with_form(form);
            Self::effect_stat(EffectId::LONE_DRUID_SPIRIT_LINK_SPEED, &laying).delta
        });
        let want = speed.move_speed;
        let held = self.modifiers.get(unit).and_then(|on_it| {
            on_it.active().find_map(|held| match held.kind {
                ModifierKind::StatMod {
                    effect: EffectId::LONE_DRUID_SPIRIT_LINK_SPEED,
                    ..
                } => Some(self.modifiers.delta(held).move_speed),
                _ => None,
            })
        });
        if held.unwrap_or(0) == want {
            return;
        }
        self.remove_modifiers_where(unit, RemovalReason::Removed, |held| {
            held.kind.effect_id() == EffectId::LONE_DRUID_SPIRIT_LINK_SPEED
        });
        if want > 0 {
            let kind = ModifierKind::stat_mod(
                EffectId::LONE_DRUID_SPIRIT_LINK_SPEED,
                speed,
                ModFlags::NONE,
            );
            self.apply_ability_mod(
                unit,
                kind,
                Some(unit),
                AbilityId::LONE_DRUID_SPIRIT_LINK,
                None,
            );
        }
        self.ensure_stats(unit);
    }

    fn tick_true_forms(&mut self) {
        for at in (0..self.lone_druid.forms.len()).rev() {
            let run = self.lone_druid.forms[at];
            if !self.alive(run.druid)
                || self.tick >= run.ends_at
                || !self.wears_effect(run.druid, EffectId::LONE_DRUID_TRUE_FORM)
            {
                self.end_true_form(at);
            } else if run.added_hp.is_none() && self.tick >= run.changes_at {
                self.lone_druid.forms[at].added_hp = Some(self.change_into_true_form(run));
            }
        }
    }
}

/// The bear's book: Return, Entangling Claws, Savage Roar, Demolish and Spirit Link, with the
/// bear's own talent tree and the talents of it its slot holds.
fn bear_book(learned: Talents) -> AbilityBook {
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
            slot(AbilityId::SPIRIT_BEAR_DEMOLISH, 1),
            slot(AbilityId::SPIRIT_BEAR_SPIRIT_LINK, 0),
            slot(AbilityId::SPIRIT_BEAR_FETCH, 0),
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
fn advance_stashed_bear_bag(bag: &mut Inventory, waited: u32) {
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
        stack.damage_mute = stack.damage_mute.saturating_sub(waited);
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
