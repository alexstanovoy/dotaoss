//! What a player means by a key or a click, turned into orders and
//! selection. A front end maps its own keys and cursor to an [`Intent`] and
//! hands it to [`App::act`]; world positions are in world units.

use dotaoss_proto::{
    AbilityId, AbilitySlot, Aim, ClientMsg, EntityId, Fixed, HeroId, ItemId, ItemSlot, Order,
    SlotId, Target, UnitKind, Vec2,
};

use crate::Source;
use crate::ui::app::{App, Tap};
use crate::ui::slots::{BAG_SLOTS, Press, Slot, order_for, press};

/// One thing a player means.
#[derive(Clone, Debug, PartialEq)]
pub enum Intent {
    /// The smart click at a world point, on the unit the front end found
    /// there (the front end alone decides what a cursor points at): attack an enemy, follow a friend,
    /// pick up an item, or walk there.
    Smart {
        at: (f32, f32),
        unit: Option<EntityId>,
    },
    /// An armed attack-move click at a world point.
    AttackAt {
        at: (f32, f32),
        unit: Option<EntityId>,
    },
    /// Walk to a world point, whatever is there.
    MoveTo((f32, f32)),
    /// Walk in the direction of a world point without pathfinding (Dota's
    /// Directional Move).
    MoveDirection((f32, f32)),
    /// Attack-move to a world point, whatever is there.
    AttackMoveTo((f32, f32)),
    /// Stop.
    Stop,
    /// Hold position.
    Hold,
    /// Press a slot, by key or by click; with `ctrl` an ability slot spends a
    /// skill point.
    Press { slot: Slot, ctrl: bool },
    /// Spend the slot taken up for aiming at a world point.
    Aimed {
        at: (f32, f32),
        unit: Option<EntityId>,
    },
    /// Let go of the slot taken up for aiming.
    CancelAim,
    /// Move an item from one slot to another.
    Swap { from: u8, to: u8 },
    /// Sell an item, or mark it for sale away from the shop.
    Sell(u8),
    /// Take a combined item apart (see [`App::can_disassemble`]).
    Disassemble(u8),
    /// Lock an item against combining, or unlock it.
    SetCombineLock { slot: u8, locked: bool },
    /// Put an item out of the bag at a world point: into an allied bag under
    /// it, or onto the ground.
    PutAt {
        slot: u8,
        at: (f32, f32),
        unit: Option<EntityId>,
    },
    /// Hand an item to a seat's hero.
    HandTo { slot: u8, seat: SlotId },
    /// Use an item on an allied unit under the cursor: Dota's Control-cast. A Mango, Lotus,
    /// Healing Salve or Clarity lands on an allied hero, one ward or Tango is given to an allied
    /// hero or courier.
    UseOn { slot: u8, unit: EntityId },
    /// Buy an item.
    Buy(u16),
    /// Take an item chosen in the tactical phase off the queue again.
    Unqueue(u16),
    /// Buy towards the quick-buy item.
    QuickBuy,
    /// Send the courier for what waits in the stash.
    CourierDeliver,
    /// Pick one's own hero; twice in a row pins the camera to it.
    SelectHero,
    /// Pick one's own courier; twice in a row pins the camera to it.
    SelectCourier,
    /// Pick whatever is at a world point, or nothing; twice pins.
    SelectUnit(Option<EntityId>),
    /// Pick a seat's body; twice pins.
    SelectSeat(SlotId),
    /// Replace the current selection with a group of controllable units.
    SelectGroup(Vec<EntityId>),
    /// Toggle a controllable unit in or out of the current selection group (Shift+click).
    ToggleSelectUnit(EntityId),
    /// Add controllable units to the current selection group (Shift+box-select or Shift+group).
    AddSelectGroup(Vec<EntityId>),
    /// Select all living controllable non-courier units; twice pins the camera.
    SelectAllUnits,
    /// Select all living controllable non-courier units except one's own hero; twice pins.
    SelectOtherUnits,
    /// Cycle the focused unit within `selected_group` (or across controllable units when 1 is selected).
    CycleSelected { reverse: bool },
    /// Watch through the next eyes: a live spectator asks the server, a
    /// replay watches as the next seat.
    NextEyes,
    /// Pick a hero in the lobby.
    PickHero(u16),
    /// Flip readiness in the lobby.
    ToggleReady,
    /// Claim captain for a seat in Captains Mode.
    SetCaptain(SlotId),
    /// Ban a hero as captain in Captains Mode.
    CmBan(u16),
    /// Draft-pick a hero as captain in Captains Mode.
    CmPick(u16),
    /// Run a console line.
    Console(String),
    /// Ask for a cheat (honoured only in a match with cheats on).
    Cheat(dotaoss_proto::Cheat),
    /// Pause or resume a replay.
    TogglePause,
    /// Play a replay twice as fast, up to 16 times.
    Faster,
    /// Play a replay half as fast, down to a quarter.
    Slower,
    /// Step a paused replay one tick.
    Step,
}

impl App {
    /// Acts on what the player means.
    pub fn act(&mut self, intent: Intent) {
        match intent {
            Intent::Smart { at, unit } => self.smart(at, unit),
            Intent::AttackAt { at, unit } => self.attack_at(at, unit),
            Intent::MoveTo(at) => self.send_movement_order(Order::Move {
                target: Target::Pos(world_vec(at)),
            }),
            Intent::MoveDirection(at) => self.send_movement_order(Order::MoveDirection {
                toward: world_vec(at),
            }),
            Intent::AttackMoveTo(at) => self.send_movement_order(Order::Attack {
                target: Target::Pos(world_vec(at)),
            }),
            Intent::Stop => self.send_movement_order(Order::Move {
                target: Target::None,
            }),
            Intent::Hold => self.send_movement_order(Order::Attack {
                target: Target::None,
            }),
            Intent::Press { slot, ctrl } => self.press_slot(slot, ctrl),
            Intent::Aimed { at, unit } => self.spend_aim(at, unit),
            Intent::CancelAim => self.clear_cursor(),
            Intent::Swap { from, to } if self.controls_selection() => {
                self.send_order(Order::Swap {
                    from: ItemSlot(from),
                    to: ItemSlot(to),
                });
            }
            Intent::Sell(slot) if self.controls_selection() => self.send_order(Order::Sell {
                slot: ItemSlot(slot),
            }),
            Intent::Disassemble(slot) if self.controls_selection() => {
                self.send_order(Order::Disassemble {
                    slot: ItemSlot(slot),
                });
            }
            Intent::SetCombineLock { slot, locked } if self.controls_selection() => {
                self.send_order(Order::SetCombineLock {
                    slot: ItemSlot(slot),
                    locked,
                });
            }
            Intent::PutAt { slot, at, unit } if self.controls_selection() => {
                self.put_at(slot, at, unit);
            }
            Intent::HandTo { slot, seat } if self.controls_selection() => {
                self.hand_to(slot, seat);
            }
            Intent::Swap { .. }
            | Intent::Sell(_)
            | Intent::Disassemble(_)
            | Intent::SetCombineLock { .. }
            | Intent::PutAt { .. }
            | Intent::HandTo { .. } => {}
            Intent::UseOn { slot, unit } => self.use_on(slot, unit),
            Intent::Buy(item) if self.in_tactical_phase() => self.queue_buy(item),
            Intent::Unqueue(item) => self.unqueue_buy(item),
            Intent::Buy(item) => self.send_order(Order::Buy { item: ItemId(item) }),
            Intent::QuickBuy => {
                if let Some(item) = self.quick_buy_next() {
                    self.send_order(Order::Buy { item: ItemId(item) });
                } else if let Some(&target) = self
                    .quick_buy_parts()
                    .first()
                    .or_else(|| self.quick_buy.targets().first())
                {
                    self.refuse_purchase(self.purchase_availability(target));
                }
            }
            Intent::CourierDeliver => self.courier_deliver(),
            other => self.act_on_view(other),
        }
    }

    /// The intents about what is watched rather than what is ordered.
    fn act_on_view(&mut self, intent: Intent) {
        match intent {
            Intent::SelectHero => {
                let hero = self.my_hero();
                let again = self.tapped_twice(Tap::Hero);
                self.choose(hero, again);
            }
            Intent::SelectCourier => {
                if let Some(courier) = self.my_courier() {
                    let again = self.tapped_twice(Tap::Courier);
                    self.choose(Some(courier), again);
                }
            }
            Intent::SelectUnit(hit) => {
                let again = hit.is_some_and(|id| self.tapped_twice(Tap::Unit(id)));
                self.choose(hit, again);
            }
            Intent::SelectSeat(seat) => {
                let body = self.body_of(seat);
                let again = self.tapped_twice(Tap::Seat(seat));
                self.choose(body, again);
            }
            Intent::SelectGroup(units) => self.select_group(units),
            Intent::ToggleSelectUnit(id) => self.toggle_select_unit(id),
            Intent::AddSelectGroup(units) => self.add_select_group(units),
            Intent::SelectAllUnits => self.select_all_units(),
            Intent::SelectOtherUnits => self.select_other_units(),
            Intent::CycleSelected { reverse } => self.cycle_selected(reverse),
            Intent::NextEyes => self.next_eyes(),
            Intent::PickHero(hero) => self
                .source
                .send(&ClientMsg::PickHero { hero: HeroId(hero) }),
            Intent::ToggleReady => {
                self.ready = !self.ready;
                let ready = self.ready;
                self.source.send(&ClientMsg::SetReady(ready));
            }
            Intent::SetCaptain(slot) => self.source.send(&ClientMsg::SetCaptain { slot }),
            Intent::CmBan(hero) => self.source.send(&ClientMsg::CmBan { hero: HeroId(hero) }),
            Intent::CmPick(hero) => self.source.send(&ClientMsg::CmPick { hero: HeroId(hero) }),
            Intent::Console(line) => match crate::commands::parse_console(&line) {
                Ok(order) => self.send_order(order),
                Err(why) => self.reject = Some((crate::ui::app::Refused::Command(why), 2.5)),
            },
            Intent::Cheat(cheat) => self.send_order(dotaoss_proto::Order::Cheat { cheat }),
            other => self.act_on_replay(other),
        }
    }

    /// The intents that drive a replay's clock.
    fn act_on_replay(&mut self, intent: Intent) {
        let Source::Replay(player) = &mut self.source else {
            return;
        };
        match intent {
            Intent::TogglePause => player.paused = !player.paused,
            Intent::Faster => player.speed = (player.speed * 2.0).min(16.0),
            Intent::Slower => player.speed = (player.speed / 2.0).max(0.25),
            Intent::Step if player.paused => player.advance_ticks(1.0),
            _ => {}
        }
    }

    /// Answers a press of one slot. What a press means is [`press`].
    fn press_slot(&mut self, slot: Slot, ctrl: bool) {
        if self.my_slot.is_none()
            || self.pov.is_some()
            || !self.controls_selection()
            || self.over.is_some()
        {
            return;
        }
        // Taken up already, a Ward Dispenser pressed again switches the kind
        // of ward it plants and stays taken up: Dota's double tap.
        if self.aiming == Some(slot)
            && let Slot::Item(at) = slot
            && self
                .item_in(at)
                .is_some_and(|item| item.dispenser.is_some())
        {
            self.send_order(Order::SwitchWard { slot: ItemSlot(at) });
            return;
        }
        // Control on an item that has something to do for an ally takes it up for one.
        if ctrl && matches!(slot, Slot::Item(_)) && self.ally_use_in(slot).is_some() {
            self.clear_cursor();
            self.aiming = Some(slot);
            self.ally_aim = Some(slot);
            return;
        }
        match press(self, slot, ctrl) {
            Press::Send(order) => {
                self.clear_cursor();
                self.send_slot_order(slot, order);
            }
            Press::Aim(slot) => {
                self.clear_cursor();
                self.aiming = Some(slot);
                if let Slot::Ability(at) = slot {
                    self.aimed_ability = self
                        .slot_unit()
                        .and_then(|unit| unit.abilities.get(usize::from(at)))
                        .map(|ability| ability.id);
                }
            }
            Press::Nothing => {}
        }
    }

    /// Sends the order of the slot taken up at what a click landed on, and
    /// lets go of the slot. A slot aimed at a unit that the click found none
    /// for stays taken up, as Dota's: no order, no word.
    fn spend_aim(&mut self, at: (f32, f32), unit: Option<EntityId>) {
        if !self.controls_selection() {
            self.clear_cursor();
            return;
        }
        let Some(slot) = self.aiming else {
            return;
        };
        if self.aiming_ally(slot) {
            // An ally is named by a unit under the click; none, and it stays taken up.
            if let Some(id) = unit
                && self.use_on_slot(slot, id)
            {
                self.clear_cursor();
            }
            return;
        }
        let target = match self.aim_in(slot) {
            Some(Aim::Vector) => {
                let end = world_vec(at);
                match self.vector_start {
                    Some(Target::Pos(start)) => Target::Vector { start, end },
                    Some(Target::Unit(unit)) => Target::VectorUnit { unit, end },
                    _ => {
                        self.vector_start = self.vector_start_at(slot, end, unit);
                        return;
                    }
                }
            }
            Some(Aim::Point) if self.aims_at_a_unit_too(slot) => {
                unit.map_or_else(|| Target::Pos(world_vec(at)), Target::Unit)
            }
            Some(Aim::Point | Aim::Tree | Aim::Building) => Target::Pos(world_vec(at)),
            Some(Aim::Unit) => match unit {
                Some(id) => Target::Unit(id),
                None => return,
            },
            Some(Aim::Own) | None => Target::None,
        };
        let displaced = matches!(slot, Slot::Ability(at)
            if self.slot_unit().and_then(|unit| unit.abilities.get(usize::from(at))).map(|ability| ability.id) != self.aimed_ability);
        self.clear_cursor();
        if !displaced {
            self.send_slot_order(slot, order_for(slot, target));
        }
    }

    /// Whether a point spell in `slot` also takes a unit (`POINT | UNIT_TARGET`, as Spectral
    /// Dagger and Lightning Bolt): a click on a unit names it. Petrify names its stone too.
    fn aims_at_a_unit_too(&self, slot: Slot) -> bool {
        let Slot::Ability(index) = slot else {
            return false;
        };
        self.slot_unit()
            .and_then(|unit| unit.abilities.get(usize::from(index)))
            .is_some_and(|ability| {
                ability.id == dotaoss_proto::AbilityId::PETRIFY
                    || dotaoss_core::ability_def(ability.id).is_some_and(|def| def.point_or_unit())
            })
    }

    fn vector_start_at(
        &self,
        slot: Slot,
        at: dotaoss_proto::Vec2,
        unit: Option<EntityId>,
    ) -> Option<Target> {
        if let Slot::Ability(slot) = slot
            && let Some(held) = self.slot_unit()?.abilities.get(usize::from(slot))
            && let Some(def) = dotaoss_core::ability_def(held.id)
            && def.unit_targeted()
        {
            return unit.map(Target::Unit);
        }
        Some(Target::Pos(at))
    }

    /// An armed attack-move click. A unit the front end found takes the
    /// attack order itself: on an ally this is the aggro-drop click.
    fn attack_at(&mut self, at: (f32, f32), unit: Option<EntityId>) {
        let unit = unit
            .filter(|id| !self.attack_closed(*id))
            .or_else(|| self.lying_at(at).map(|lying| lying.id));
        let target = match unit {
            Some(target) => Target::Unit(target),
            None => Target::Pos(world_vec(at)),
        };
        self.send_movement_order(Order::Attack { target });
    }

    /// A smart click: an enemy found is attacked, one of this side's own is
    /// followed, an item lying there is picked up, open ground is walked to.
    fn smart(&mut self, at: (f32, f32), unit: Option<EntityId>) {
        let Some(view) = self.view() else {
            self.send_movement_order(Order::Move {
                target: Target::Pos(world_vec(at)),
            });
            return;
        };
        // A unit that cannot be attacked from here is no target: the click is on the ground.
        let unit = unit.filter(|id| !self.attack_closed(*id));
        let order = if let Some(id) = unit {
            let own = view
                .unit(id)
                .is_some_and(|unit| Some(unit.team) == self.ordering_team());
            let target = Target::Unit(id);
            if own {
                Order::Move { target }
            } else {
                Order::Attack { target }
            }
        } else if let Some(lying) = self.lying_at(at) {
            Order::Take {
                target: Target::Unit(lying.id),
            }
        } else {
            Order::Move {
                target: Target::Pos(world_vec(at)),
            }
        };
        self.send_movement_order(order);
    }

    /// Dispatches a movement or combat order to all controllable non-courier units when
    /// `self.unified_orders` is active, to each unit in `self.selected_group` when multiple
    /// controllable units are selected, or to the single active ordering unit otherwise.
    fn send_movement_order(&mut self, order: Order) {
        if self.unified_orders {
            let units = self.controllable_units(true, false);
            if !units.is_empty() {
                for id in units {
                    self.send_order_to(Some(id), order);
                }
                return;
            }
        }
        if self.controls_selection() && self.selected_group.len() > 1 {
            let units = self.selected_group.clone();
            for id in units {
                if self.is_living_controllable(id) {
                    self.send_order_to(Some(id), order);
                }
            }
            return;
        }
        self.send_order(order);
    }

    /// Replaces the current selection with a filtered, deduplicated group of living controllable units.
    fn select_group(&mut self, units: Vec<EntityId>) {
        let my_hero = self.my_hero();
        let mut hero_first = Vec::new();
        let mut others = Vec::new();
        for id in units {
            if !self.is_living_controllable(id) || hero_first.contains(&id) || others.contains(&id)
            {
                continue;
            }
            if Some(id) == my_hero {
                hero_first.push(id);
            } else {
                others.push(id);
            }
        }
        hero_first.extend(others);
        hero_first.truncate(crate::ui::app::MAX_SELECTED_UNITS);
        if hero_first.is_empty() {
            return;
        }
        self.selected = hero_first.first().copied();
        self.selected_group = hero_first;
        self.selection_controllable = true;
        self.clear_cursor();
    }

    /// Toggles `id` in or out of the current controllable selection group.
    fn toggle_select_unit(&mut self, id: EntityId) {
        if self.selection_controllable && self.selected_group.contains(&id) {
            if self.selected_group.len() > 1 {
                self.selected_group.retain(|&u| u != id);
                if self.selected == Some(id) {
                    self.selected = self.selected_group.first().copied();
                }
                self.clear_cursor();
            }
            return;
        }
        if !self.is_living_controllable(id) {
            return;
        }
        if !self.controls_selection() || (self.selected.is_some() && !self.selection_controllable) {
            self.selected_group.clear();
            self.selected = None;
        } else {
            let mut kept = std::mem::take(&mut self.selected_group);
            kept.retain(|&u| self.is_living_controllable(u));
            self.selected_group = kept;
            if self.selected_group.is_empty()
                && let Some(cur) = self
                    .selected
                    .filter(|&u| self.is_living_controllable(u))
                    .or_else(|| {
                        self.my_standing_hero()
                            .filter(|&u| self.is_living_controllable(u))
                    })
            {
                self.selected_group.push(cur);
                self.selected = Some(cur);
            }
        }
        if !self.selected_group.contains(&id)
            && self.selected_group.len() < crate::ui::app::MAX_SELECTED_UNITS
        {
            self.selected_group.push(id);
        }
        if !self.selected_group.is_empty() {
            if self
                .selected
                .is_none_or(|sel| !self.selected_group.contains(&sel))
            {
                self.selected = self.selected_group.first().copied();
            }
            self.selection_controllable = true;
            self.clear_cursor();
        }
    }

    /// Adds controllable living units to the current controllable selection group.
    fn add_select_group(&mut self, units: Vec<EntityId>) {
        let incoming: Vec<EntityId> = units
            .into_iter()
            .filter(|&id| self.is_living_controllable(id))
            .collect();
        if incoming.is_empty() {
            return;
        }
        if !self.controls_selection() || (self.selected.is_some() && !self.selection_controllable) {
            self.selected_group.clear();
            self.selected = None;
        } else {
            let mut kept = std::mem::take(&mut self.selected_group);
            kept.retain(|&u| self.is_living_controllable(u));
            self.selected_group = kept;
            if self.selected_group.is_empty()
                && let Some(cur) = self
                    .selected
                    .filter(|&u| self.is_living_controllable(u))
                    .or_else(|| {
                        self.my_standing_hero()
                            .filter(|&u| self.is_living_controllable(u))
                    })
            {
                self.selected_group.push(cur);
                self.selected = Some(cur);
            }
        }
        let my_hero = self.my_hero();
        for id in incoming {
            if self.selected_group.contains(&id) {
                continue;
            }
            if self.selected_group.len() >= crate::ui::app::MAX_SELECTED_UNITS {
                break;
            }
            if Some(id) == my_hero && self.selected_group.is_empty() {
                self.selected_group.insert(0, id);
            } else {
                self.selected_group.push(id);
            }
        }
        if !self.selected_group.is_empty() {
            if self
                .selected
                .is_none_or(|sel| !self.selected_group.contains(&sel))
            {
                self.selected = self.selected_group.first().copied();
            }
            self.selection_controllable = true;
            self.clear_cursor();
        }
    }

    /// Selects all living controllable non-courier units, pinning the camera on a double-tap.
    fn select_all_units(&mut self) {
        let again = self.tapped_twice(Tap::AllUnits);
        let mut units = self.controllable_units(true, false);
        units.truncate(crate::ui::app::MAX_SELECTED_UNITS);
        if units.is_empty() {
            return;
        }
        let first = units.first().copied();
        self.selected = first;
        self.selected_group = units;
        self.selection_controllable = true;
        self.clear_cursor();
        if again {
            self.pin_to(first);
        }
    }

    /// Selects all living controllable non-courier units except one's own hero, pinning on a double-tap.
    fn select_other_units(&mut self) {
        let again = self.tapped_twice(Tap::OtherUnits);
        let mut units = self.controllable_units(false, false);
        units.truncate(crate::ui::app::MAX_SELECTED_UNITS);
        if units.is_empty() {
            return;
        }
        let first = units.first().copied();
        self.selected = first;
        self.selected_group = units;
        self.selection_controllable = true;
        self.clear_cursor();
        if again {
            self.pin_to(first);
        }
    }

    /// Cycles the focused unit within `selected_group`, or across controllable units when at most one is selected.
    fn cycle_selected(&mut self, reverse: bool) {
        if !self.controls_selection() {
            return;
        }
        if self.selected_group.len() > 1 {
            let len = self.selected_group.len();
            let cur = self
                .selected
                .and_then(|sel| self.selected_group.iter().position(|&id| id == sel))
                .unwrap_or(0);
            let next = if reverse {
                (cur + len - 1) % len
            } else {
                (cur + 1) % len
            };
            self.selected = Some(self.selected_group[next]);
            self.clear_cursor();
            return;
        }
        let all = self.controllable_units(true, false);
        if all.len() > 1 {
            let len = all.len();
            let cur_id = self.commanded();
            let next_idx = match cur_id.and_then(|id| all.iter().position(|&u| u == id)) {
                Some(cur) => {
                    if reverse {
                        (cur + len - 1) % len
                    } else {
                        (cur + 1) % len
                    }
                }
                None => 0,
            };
            let chosen = all[next_idx];
            self.selected = Some(chosen);
            self.selected_group.clear();
            self.selected_group.push(chosen);
            self.selection_controllable = true;
            self.clear_cursor();
        }
    }

    /// Puts a bag item out at a world point. Whoever the panel is about puts
    /// it: the courier lays its own load out the way the hero does. Its own
    /// body under the cursor reads as the ground at its feet. What the stash
    /// holds stays put.
    fn put_at(&mut self, slot: u8, at: (f32, f32), unit: Option<EntityId>) {
        if slot >= BAG_SLOTS {
            return;
        }
        let carrier = self.commanded();
        let target = unit
            .filter(|id| Some(*id) != carrier && self.takes_a_handover(*id))
            .map(Target::Unit)
            .unwrap_or(Target::Pos(world_vec(at)));
        self.send_order(Order::Put {
            slot: ItemSlot(slot),
            target,
        });
    }

    /// Hands a bag item to an allied seat's body wherever it stands.
    fn hand_to(&mut self, slot: u8, seat: SlotId) {
        let ally = self
            .player(seat)
            .is_some_and(|p| Some(p.team) == self.my_team());
        if slot < BAG_SLOTS
            && ally
            && let Some(body) = self.body_of(seat)
        {
            self.send_order(Order::Put {
                slot: ItemSlot(slot),
                target: Target::Unit(body),
            });
        }
    }

    /// Uses a bag item on an allied unit other than whoever the panel is about.
    fn use_on(&mut self, slot: u8, ally: EntityId) {
        if slot < BAG_SLOTS {
            self.use_on_slot(Slot::Item(slot), ally);
        }
    }

    /// Sends the use of an item slot on an allied unit, if the item does anything for one and
    /// the unit is one it can: a hero for an effect, a hero or courier for a give. Whether it
    /// was sent.
    fn use_on_slot(&mut self, slot: Slot, ally: EntityId) -> bool {
        if !self.controls_selection() {
            return false;
        }
        let Some(use_on) = self.ally_use_in(slot) else {
            return false;
        };
        let fits = match use_on {
            dotaoss_core::AllyUse::Give { .. } => self.takes_a_handover(ally),
            dotaoss_core::AllyUse::Effect { .. } => self.is_allied_hero(ally),
        };
        if fits && Some(ally) != self.commanded() {
            self.send_slot_order(slot, order_for(slot, Target::Unit(ally)));
        }
        fits && Some(ally) != self.commanded()
    }

    /// Whether a unit is a hero of this side.
    fn is_allied_hero(&self, id: EntityId) -> bool {
        self.view().is_some_and(|view| {
            view.unit(id)
                .is_some_and(|u| Some(u.team) == self.my_team() && matches!(u.kind, UnitKind::Hero))
        })
    }

    /// Whether a unit is one an item can be handed to: an allied hero or
    /// courier.
    fn takes_a_handover(&self, id: EntityId) -> bool {
        let Some(view) = self.view() else {
            return false;
        };
        view.unit(id).is_some_and(|u| {
            Some(u.team) == self.my_team() && matches!(u.kind, UnitKind::Hero | UnitKind::Courier)
        })
    }

    /// Sends the courier for what waits in the stash.
    fn courier_deliver(&mut self) {
        if let Some(courier) = self.my_courier()
            && let Some(slot) = self.courier_slot(AbilityId::TAKE_STASH.0)
        {
            self.send_order_to(
                Some(courier),
                Order::Cast {
                    slot: AbilitySlot(slot),
                    target: Target::None,
                },
            );
        }
    }

    /// Moves on to the next eyes to watch through: everything, then each
    /// seat in turn.
    fn next_eyes(&mut self) {
        let seats: Vec<SlotId> = self
            .view()
            .map(|view| view.players.iter().map(|player| player.slot).collect())
            .unwrap_or_default();
        let next = |current: Option<SlotId>| match current {
            None => seats.first().copied(),
            Some(current) => seats
                .iter()
                .position(|slot| *slot == current)
                .and_then(|at| seats.get(at + 1))
                .copied(),
        };
        match &self.source {
            Source::Live(_) if self.my_slot.is_none() => {
                let prev_fog = self.fog_team();
                self.eyes = next(self.eyes);
                let seat = self.eyes;
                self.on_viewer_changed();
                let next_fog = seat.and_then(|s| self.player(s)).map(|p| p.team);
                if next_fog != prev_fog {
                    self.flush_pov_caches(next_fog);
                }
                self.source.send(&ClientMsg::ViewAs { seat });
            }
            Source::Replay(_) => {
                let prev_fog = self.fog_team();
                self.pov = next(self.pov);
                self.my_slot = self.pov;
                self.on_viewer_changed();
                if self.fog_team() != prev_fog {
                    self.flush_pov_caches(None);
                }
            }
            Source::Live(_) => {}
        }
    }
}

/// How near a click must be to an item lying on the ground to take it.
pub const LOOT_REACH: f32 = 35.0;
/// How near a click must be to a rune to walk to it.
pub const RUNE_REACH: f32 = 60.0;

/// An item or a rune lying where a smart click would take it, and how near the click had to be.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lying {
    pub id: EntityId,
    pub pos: Vec2,
    pub reach: f32,
}

impl App {
    /// Whether a view of the whole map's `seen_by` says the viewing side sees what it tells of.
    /// A side's own view holds only what it sees.
    pub(super) fn sees(&self, seen_by: Option<dotaoss_proto::SeenBy>) -> bool {
        match (seen_by, self.fog_team()) {
            (Some(by), Some(side)) => by.by(side),
            _ => true,
        }
    }

    /// The ground item nearest a world point, within its reach, among those the viewing side
    /// sees. A view of the whole map (a replay, a spectator's) holds what its side does not
    /// see; those are neither taken, nor named, nor shown to be.
    pub fn loot_at(&self, (wx, wy): (f32, f32)) -> Option<Lying> {
        let loot = self
            .view()?
            .loot
            .iter()
            .filter(|l| self.sees(l.seen_by))
            .map(|l| Lying {
                id: l.id,
                pos: l.pos,
                reach: LOOT_REACH,
            });
        nearest(wx, wy, loot)
    }

    /// The rune nearest a world point, within its reach, among those the viewing side sees.
    pub fn rune_at(&self, (wx, wy): (f32, f32)) -> Option<Lying> {
        let runes = self
            .view()?
            .runes
            .iter()
            .filter(|r| self.sees(r.seen_by))
            .map(|r| Lying {
                id: r.id,
                pos: r.pos,
                reach: RUNE_REACH,
            });
        nearest(wx, wy, runes)
    }

    /// The item, else the rune, that a smart click at a world point takes.
    pub fn lying_at(&self, at: (f32, f32)) -> Option<Lying> {
        self.loot_at(at).or_else(|| self.rune_at(at))
    }

    /// Whether a click that attacks this unit would go nowhere now: its kind is attacked only
    /// from inside a boss pit (Roshan), and the unit this client commands stands outside them
    /// ([`dotaoss_core::attackable_from`], the rule the server holds the attack to). The front end
    /// shows no attack cursor on it then, and a click on it is a click on the ground under it.
    pub fn attack_closed(&self, unit: EntityId) -> bool {
        let (Some(view), Some(session)) = (self.view(), self.session()) else {
            return false;
        };
        let Some(target) = view.unit(unit) else {
            return false;
        };
        let Some(from) = self.commanded().and_then(|id| view.unit(id)) else {
            return false;
        };
        !dotaoss_core::attackable_from(session.map(), target.kind, from.pos)
    }

    /// Whether a click on the ground gives the hero an order now: the seat's hero stands, what is
    /// picked is the seat's to drive, the match is on and the stream is live.
    pub fn gives_orders(&self) -> bool {
        let drives_created = self
            .ordering_unit()
            .and_then(|id| self.view()?.unit(id)?.owner)
            .is_some_and(|owner| self.created_seat(owner));
        let drives_living = self
            .ordering_unit()
            .is_some_and(|id| self.is_living_controllable(id))
            || (self.selection_controllable
                && self
                    .selected_group
                    .iter()
                    .any(|&id| self.is_living_controllable(id)));
        (self.my_standing_hero().is_some() || drives_created || drives_living)
            && self.controls_selection()
            && self.over.is_none()
            && matches!(self.source, Source::Live(_))
    }
}

/// The candidate nearest a world point among those within their own reach of
/// it, the first one listed on a tie.
fn nearest(wx: f32, wy: f32, candidates: impl Iterator<Item = Lying>) -> Option<Lying> {
    let mut best: Option<(f32, Lying)> = None;
    for lying in candidates {
        let dx = lying.pos.x.to_f32() - wx;
        let dy = lying.pos.y.to_f32() - wy;
        let dist = (dx * dx + dy * dy).sqrt();
        if dist <= lying.reach && best.is_none_or(|(b, _)| dist < b) {
            best = Some((dist, lying));
        }
    }
    best.map(|(_, lying)| lying)
}

/// A world position as the wire carries it.
pub fn world_vec((x, y): (f32, f32)) -> Vec2 {
    Vec2 {
        x: Fixed {
            raw: (x * 65536.0) as i32,
        },
        y: Fixed {
            raw: (y * 65536.0) as i32,
        },
    }
}
