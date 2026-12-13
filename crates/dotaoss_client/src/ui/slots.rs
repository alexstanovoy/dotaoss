//! What sits in a slot of the panel: how pressing it is answered, and how it
//! is drawn.
//!
//! Nothing here asks whether an order would succeed: a press of what can be
//! used is sent whatever state the slot is in, and the server names what was
//! wrong with it. What works on its own is never used, so pressing it is
//! nothing at all, as in Dota.

use dotaoss_proto::{
    AbilitySlot, AbilityView, Aim, EntityId, ItemSlot, ItemView, Order, Target, UnitView,
};

use crate::ui::app::App;

/// How many item slots a hero carries on itself: inventory and backpack.
pub const BAG_SLOTS: u8 = crate::limits::HERO_ITEM_SLOTS as u8;

/// How many of those are the inventory proper, where items work.
pub const INVENTORY_SLOTS: u8 = dotaoss_core::rules::INVENTORY_SLOTS as u8;

/// The hero's town portal slot, Dota's own slot for scrolls beside the
/// inventory.
pub const TOWN_PORTAL_SLOT: u8 = ItemSlot::TOWN_PORTAL.0;

/// The hero's neutral item slot, Dota's own slot above the town portal scroll.
pub const NEUTRAL_SLOT: u8 = ItemSlot::NEUTRAL.0;

/// One slot of the bottom panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    /// An ability slot of whatever is commanded.
    Ability(u8),
    /// An item slot of this seat: inventory, backpack, stash, then the town
    /// portal slot.
    Item(u8),
}

/// What pressing a slot asks for.
#[derive(Clone, Debug, PartialEq)]
pub enum Press {
    /// Send this order now.
    Send(Order),
    /// Take the slot up to be aimed; the next click in the world spends it.
    Aim(Slot),
    /// Nothing to press: the slot holds nothing, holds a passive, or holds
    /// it somewhere a press cannot reach.
    Nothing,
}

/// How a slot is drawn.
///
/// The states are not exclusive: what has no points in it is unusable as well
/// as unlearned, and a passive may sit on a cooldown of its own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Look {
    /// Whether anything is in the slot at all.
    pub filled: bool,
    /// Whether it has been learned. Always true for an item.
    pub learned: bool,
    /// Whether it looks ready: learned, not passive, off cooldown and
    /// affordable; an item also active in the inventory with charges left.
    pub usable: bool,
    /// Whether it is a toggle that is currently on.
    pub toggled: bool,
    /// Whether it works on its own and is never used.
    pub passive: bool,
    /// Ticks before it may be used again. Zero when nothing is owed.
    pub cooldown_left: u32,
}

impl App {
    /// What the observed working inventory contributes, including passive state.
    pub fn carried_of(&self, unit: &UnitView) -> dotaoss_core::Carried {
        crate::lasthit::carried_of(unit)
    }

    /// The unit whose ability slots the panel is about.
    pub fn slot_unit(&self) -> Option<&UnitView> {
        let commanded = self.commanded()?;
        self.view()?.unit(commanded)
    }

    /// Whether a Disassemble of what sits in an item slot would be carried
    /// out: the item can be taken apart now, and a stash slot is in reach of
    /// the commanded unit, as the server asks.
    pub fn can_disassemble(&self, slot: u8) -> bool {
        let in_reach = slot < BAG_SLOTS
            || self
                .my_slot
                .and_then(|slot| self.player(slot))
                .is_some_and(|player| player.respawn_left > 0)
            || self
                .commanded()
                .and_then(|id| self.unit_carrier(id))
                .is_some_and(|carrier| carrier.shops.base);
        in_reach
            && self
                .item_in(slot)
                .is_some_and(|item| item.disassembly.is_some())
    }

    /// Whether what sits in an item slot is locked against combining: `None`
    /// for an empty slot or a unit of another side.
    pub fn combine_lock_of(&self, slot: u8) -> Option<bool> {
        self.item_in(slot)?.locked
    }

    /// What one's own hero carries while it lies dead and is the one
    /// commanded: its kit, as the server tells it.
    fn dead_kit(&self) -> Option<&dotaoss_proto::Kit> {
        let player = self.player(self.my_slot?)?;
        let commanded = self.commanded()?;
        (player.respawn_left > 0 && player.unit == Some(commanded))
            .then_some(player.kit.as_ref())
            .flatten()
    }

    /// Whether the map permits a placement preview at this point.
    pub fn placement_allowed(&self, slot: Slot, at: (f32, f32)) -> bool {
        match slot {
            Slot::Ability(_) => true,
            Slot::Item(slot) => self
                .item_in(slot)
                .and_then(|item| dotaoss_core::item_def(item.id))
                .zip(self.session())
                .is_some_and(|(def, session)| {
                    def.effect
                        .placement_allowed(session.map(), super::intent::world_vec(at))
                }),
        }
    }

    /// The server's eligibility for a sale from the commanded dead hero's
    /// kit or stash. Purchase history stays on the server.
    pub fn dead_sale_allowed(&self, slot: u8) -> Option<bool> {
        let kit = self.dead_kit()?;
        Some(
            1u32.checked_shl(u32::from(slot))
                .is_some_and(|bit| kit.sellable_slots & bit != 0),
        )
    }

    /// What sits in one item slot of the panel.
    ///
    /// The bag slots are the commanded unit's, a courier's as readily as the
    /// hero's, a dead hero's from its kit (it may still swap them, as in
    /// Dota). The stash is the seat's own whatever is commanded, and the
    /// town portal slot is a hero's alone.
    pub fn item_in(&self, slot: u8) -> Option<ItemView> {
        if slot == NEUTRAL_SLOT {
            if self.my_slot.is_none() || self.pov.is_some() || !self.controls_selection() {
                return None;
            }
            let owner = self.panel_slot()?;
            let neutral = match self.slot_unit() {
                Some(body) => body.neutral,
                None => self.dead_kit()?.neutral,
            }?;
            return crate::neutral_as_item(neutral, owner);
        }
        if slot == TOWN_PORTAL_SLOT {
            return match self.slot_unit() {
                Some(unit) => unit.town_portal,
                None => self.dead_kit()?.town_portal,
            };
        }
        if slot < BAG_SLOTS {
            let items = match self.slot_unit() {
                Some(unit) => &unit.items,
                None => &self.dead_kit()?.items,
            };
            items.get(usize::from(slot)).copied().flatten()
        } else {
            self.player(self.my_slot?)?
                .stash
                .as_ref()?
                .get(usize::from(slot - BAG_SLOTS))
                .copied()
                .flatten()
        }
    }

    /// How one slot is aimed, and nothing for one that cannot be used at all. A slot taken up
    /// for an ally is aimed at a unit.
    pub fn aim_in(&self, slot: Slot) -> Option<Aim> {
        let aim = filled(self, slot).flatten();
        if aim.is_some() && self.aiming_ally(slot) {
            Some(Aim::Unit)
        } else {
            aim
        }
    }

    /// What an item in a slot does for an allied unit, where Dota lets it (Control held).
    pub fn ally_use_in(&self, slot: Slot) -> Option<dotaoss_core::AllyUse> {
        let Slot::Item(at) = slot else {
            return None;
        };
        dotaoss_core::item_def(self.item_in(at)?.id)?.ally
    }

    /// Whether a slot is taken up for an ally.
    pub fn aiming_ally(&self, slot: Slot) -> bool {
        self.aiming == Some(slot) && self.ally_aim == Some(slot)
    }

    /// How far one slot reaches, in world units: its own reach lengthened by the cast range bonus
    /// of what the unit is shown carrying, as the server lengthens every reach (a Blink Dagger's
    /// and a hook's travel too).
    pub fn reach_of(&self, slot: Slot) -> i32 {
        if let Slot::Ability(at) = slot
            && let Some(held) = self
                .slot_unit()
                .and_then(|unit| unit.abilities.get(usize::from(at)))
            && held.id == dotaoss_proto::AbilityId::ARCANE_ORB
        {
            return held.range.unwrap_or(0);
        }
        let bonus = self
            .slot_unit()
            .map_or(0, |unit| crate::lasthit::carried_of(unit).cast_range_bonus);
        dotaoss_core::lengthened_reach(self.own_reach_of(slot), bonus)
    }

    fn own_reach_of(&self, slot: Slot) -> i32 {
        match slot {
            Slot::Ability(at) => self.slot_unit().map_or(0, |unit| {
                unit.abilities
                    .get(usize::from(at))
                    .and_then(|held| held.range)
                    .unwrap_or(0)
            }),
            Slot::Item(at) => self.item_in(at).map_or(0, |item| item.range),
        }
    }

    /// The radius of the area one slot's use takes in, in world units; zero for
    /// one that takes in none (a ward's is what it gives, a view of the item's data, no rule of
    /// the match). Both hero abilities (derived from `dotaoss_core::ability_data`) and items apply
    /// the user's AoE bonus via `dotaoss_core::widened` where marked `affected_by_aoe_increase`.
    pub fn area_of(&self, slot: Slot) -> i32 {
        match slot {
            Slot::Ability(at) => {
                let Some(unit) = self.slot_unit() else {
                    return 0;
                };
                let Some(held) = unit.abilities.get(usize::from(at)) else {
                    return 0;
                };
                let ctx = self.ability_eval_context(unit);
                crate::ability_read::ability_area_radius(
                    held.id,
                    held.level.unwrap_or(0).max(1),
                    &ctx,
                )
            }
            Slot::Item(at) => self
                .item_in(at)
                .and_then(|item| {
                    let def = dotaoss_core::item_def(item.id)?;
                    match def.effect {
                        // A ward's circle is what the planted ward gives, no radius of its user's.
                        dotaoss_core::UseSpec::Ward { .. } => def.radius_at(item.level),
                        _ => def
                            .radius()
                            .or_else(|| def.auras.iter().map(|aura| aura.radius).max())
                            .map(|radius| {
                                let bonus = self
                                    .slot_unit()
                                    .map_or(0, |unit| self.carried_of(unit).aoe_bonus);
                                dotaoss_core::widened(radius, bonus)
                            }),
                    }
                })
                .unwrap_or(0),
        }
    }

    fn ability_eval_context(
        &self,
        unit: &UnitView,
    ) -> crate::ability_read::AbilityEvalContext<'static> {
        match self.view() {
            Some(view) => crate::ability_read::AbilityEvalContext::observed(unit, view),
            None => crate::ability_read::AbilityEvalContext::from_unit(unit),
        }
    }
}

/// Which order pressing a slot means.
///
/// With `ctrl` held an ability slot spends a skill point instead of casting.
/// A slot that is aimed is taken up rather than sent, and reaching for one
/// already taken up aims it at whoever holds it, so a salve is drunk with two
/// presses of its own key and no click at all. Enemy-only abilities (such as
/// Dismember) never self-target on double-tap.
pub fn press(app: &App, slot: Slot, ctrl: bool) -> Press {
    let edda_in = |at| {
        app.item_in(at)
            .filter(|item| item.id == dotaoss_proto::ItemId::ELDWURMS_EDDA)
            .and_then(|item| dotaoss_core::item_def(item.id))
            .is_some_and(|def| dotaoss_core::can_use_item_slot(usize::from(at), def))
    };
    if let Slot::Item(at) = slot
        && edda_in(at)
    {
        return Press::Aim(slot);
    }
    if !ctrl
        && let Slot::Ability(at) = slot
        && let Some(Slot::Item(item)) = app.aiming
        && edda_in(item)
    {
        return if app
            .slot_unit()
            .and_then(|unit| unit.abilities.get(usize::from(at)))
            .is_some_and(|ability| {
                dotaoss_core::heroes::winter_wyvern::edda_can_upgrade(ability.id)
            }) {
            Press::Send(Order::ConsumeEdda {
                slot: AbilitySlot(at),
            })
        } else {
            Press::Nothing
        };
    }
    let held = filled(app, slot);
    if !ctrl
        && app.aiming == Some(slot)
        && let Some(Some(aim)) = held
    {
        return double_tap(app, slot, aim);
    }
    decide(slot, ctrl, held, app.aiming, app.commanded())
}

fn double_tap(app: &App, slot: Slot, aim: Aim) -> Press {
    use dotaoss_proto::AlternateAction as Alt;
    let fountain = || {
        let team = app.ordering_team()?;
        if let Some(statics) = app.statics() {
            return Some(statics.fountains()[dotaoss_core::side_index(team)?]);
        }
        let map = app.scenery_map()?;
        Some(dotaoss_core::fountain_pos(dotaoss_core::map_of(map), team))
    };
    let (action, fountain_none) = match slot {
        Slot::Ability(at) => {
            let Some(unit) = app.slot_unit() else {
                return Press::Nothing;
            };
            let Some(ability) = unit.abilities.get(usize::from(at)) else {
                return Press::Nothing;
            };
            let eff = dotaoss_core::ability_def(ability.id).map(|def| {
                let ctx = app.ability_eval_context(unit);
                ctx.targeting(def, ability.on)
            });
            let action = ability.alternate_action.or_else(|| {
                let eff = eff.as_ref()?;
                let upgrades = app
                    .view()
                    .and_then(|view| {
                        unit.owner
                            .and_then(|owner| view.player(owner))
                            .and_then(|player| player.upgrades)
                    })
                    .unwrap_or_default();
                dotaoss_core::ability_alternate_action(eff, ability.passive, upgrades)
            });
            let fountain_none = aim == Aim::Building
                || eff
                    .as_ref()
                    .is_some_and(|def| dotaoss_core::ability_aimed_right(def, &Target::None));
            (action, fountain_none)
        }
        Slot::Item(at) => {
            let Some(item) = app.item_in(at) else {
                return Press::Nothing;
            };
            let action = item.alternate_action.or_else(|| {
                let def = dotaoss_core::item_def(item.id)?;
                dotaoss_core::item_alternate_action(def, item.aim)
            });
            (action, aim == Aim::Building)
        }
    };
    match action {
        Some(Alt::Fountain) if fountain_none => Press::Send(order_for(slot, Target::None)),
        Some(Alt::Fountain) => fountain().map_or(Press::Nothing, |pos| {
            Press::Send(order_for(slot, Target::Pos(pos)))
        }),
        Some(Alt::NoneTarget) => Press::Send(order_for(slot, Target::None)),
        Some(Alt::SelfUnit) => app.commanded().map_or(Press::Nothing, |id| {
            Press::Send(order_for(slot, Target::Unit(id)))
        }),
        Some(Alt::SelfPosition) => app.slot_unit().map_or(Press::Nothing, |unit| {
            Press::Send(order_for(slot, Target::Pos(unit.pos)))
        }),
        Some(Alt::SwitchMode) => match slot {
            Slot::Item(at) if app.item_in(at).is_some_and(|item| item.dispenser.is_some()) => {
                Press::Send(Order::SwitchWard { slot: ItemSlot(at) })
            }
            _ => Press::Nothing,
        },
        Some(Alt::ToggleAuto) | None => Press::Nothing,
    }
}

/// Which order a press means, from the few facts that settle it.
///
/// `held` says whether the slot holds anything and how it is aimed: the outer
/// answer is whether anything is there, the inner one how it is aimed, absent
/// for a passive, which is never used. `aiming` is the slot already taken up,
/// and `commanded` whoever the panel is about.
pub fn decide(
    slot: Slot,
    ctrl: bool,
    held: Option<Option<Aim>>,
    aiming: Option<Slot>,
    commanded: Option<EntityId>,
) -> Press {
    if let Slot::Ability(at) = slot
        && ctrl
    {
        return Press::Send(Order::Learn {
            slot: AbilitySlot(at),
        });
    }
    // An empty slot, and a passive: Dota answers a press of either with
    // nothing, no error and no sound.
    let Some(Some(aim)) = held else {
        return Press::Nothing;
    };
    if aiming == Some(slot) {
        match aim {
            Aim::Building => return Press::Send(order_for(slot, Target::None)),
            Aim::Unit => {
                return commanded.map_or(Press::Nothing, |id| {
                    Press::Send(order_for(slot, Target::Unit(id)))
                });
            }
            _ => {}
        }
    }
    match aim {
        Aim::Own => Press::Send(order_for(slot, Target::None)),
        Aim::Point | Aim::Unit | Aim::Tree | Aim::Building | Aim::Vector => Press::Aim(slot),
    }
}

/// What one slot holds, in the shape [`decide`] takes as `held`.
fn filled(app: &App, slot: Slot) -> Option<Option<Aim>> {
    match slot {
        Slot::Ability(at) => app
            .slot_unit()?
            .abilities
            .get(usize::from(at))
            .filter(|held| held.id != dotaoss_proto::AbilityId::EMPTY)
            .map(|held| (!held.passive).then_some(held.aim)),
        Slot::Item(at) => {
            let item = app.item_in(at)?;
            let def = dotaoss_core::item_def(item.id)?;
            dotaoss_core::can_use_item_slot(usize::from(at), def).then_some(item.aim)
        }
    }
}

/// The order one slot sends at a target.
pub fn order_for(slot: Slot, target: Target) -> Order {
    match slot {
        Slot::Ability(at) => Order::Cast {
            slot: AbilitySlot(at),
            target,
        },
        Slot::Item(at) => Order::Use {
            slot: ItemSlot(at),
            target,
        },
    }
}

/// How one ability slot should be drawn, given the mana its holder has.
/// `usable` requires provable resource readiness; caster control and targets need a unit view.
pub fn ability_look(held: Option<&AbilityView>, mana: i32) -> Look {
    let Some(held) = held.filter(|held| held.id != dotaoss_proto::AbilityId::EMPTY) else {
        return Look::default();
    };
    Look {
        filled: true,
        learned: held.level.is_some_and(|level| level > 0),
        usable: crate::order_legality::ability_resources(held, mana).is_legal(),
        toggled: held.on,
        passive: held.passive,
        cooldown_left: held.cooldown_left,
    }
}

/// How one item slot should be drawn.
///
/// `at` identifies the slot so backpack use honors the item's slot rule.
/// `mana` is what its holder has.
pub fn item_look(item: Option<&ItemView>, at: u8, mana: i32) -> Look {
    let Some(item) = item else {
        return Look::default();
    };
    Look {
        filled: true,
        learned: true,
        usable: crate::order_legality::item_resources(item, ItemSlot(at), mana).is_legal(),
        toggled: false,
        // An item with nothing to activate is worn rather than used, which is
        // what a passive ability is.
        passive: item.aim.is_none(),
        cooldown_left: item.cooldown_left.max(item.mute_left),
    }
}
