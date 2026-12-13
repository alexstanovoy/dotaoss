//! Dota's "Require Hold/Stop" options: while the hero channels, an order to
//! its body waits for the channel to end instead of breaking it, and only a
//! stop or a hold breaks it. As Dota has it, only the last order given while
//! the channel runs is carried out then; orders given queued, and casts and
//! uses that leave a channel be, go on as they would.

use dotaoss_proto::{Order, StatusFlags, Target};

use crate::orders::IssuedOrder;
use crate::ui::app::App;

/// Which of the hero's channels hold the orders back (all off in Dota until
/// the player turns them on).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ChannelStops {
    /// A teleport: the Town Portal Scroll and the like.
    pub teleport: bool,
    /// Any other channelled ability or item.
    pub channels: bool,
}

impl App {
    /// Whether the hero is channeling and the player's options hold non-stop orders for it.
    pub(crate) fn channel_holds_orders(&self) -> bool {
        let (Some(view), Some(slot)) = (self.view(), self.my_slot) else {
            return false;
        };
        let Some(hero) = self.my_hero().and_then(|id| view.unit(id)) else {
            return false;
        };
        if hero.statuses.bits & StatusFlags::CHANNELLING == 0 {
            return false;
        }
        // A scroll's channel, or an ability's that Dota classes as a
        // teleport (a Twin Gate's warp).
        let teleporting = view.teleports.iter().any(|teleport| teleport.slot == slot)
            || hero
                .channel
                .and_then(|channel| dotaoss_core::ability_def(channel.ability))
                .is_some_and(|def| def.teleport);
        if teleporting {
            self.channel_stops.teleport
        } else {
            self.channel_stops.channels
        }
    }

    /// Whether an order of the hero is kept back until the channel ends: one
    /// given unqueued to the body that is neither a stop or a hold, nor a cast
    /// or use that leaves a channel be, nor one the channel goes on through.
    pub(crate) fn held_by_channel(&self, issued: &IssuedOrder) -> bool {
        let for_my_hero = issued.unit.is_none() || issued.unit == self.my_hero();
        if issued.queue || !for_my_hero || !dotaoss_core::order_queues(issued.order) {
            return false;
        }
        if matches!(
            issued.order,
            Order::Move {
                target: Target::None
            } | Order::Attack {
                target: Target::None
            }
        ) {
            return false;
        }
        self.channel_holds_orders()
            && !self.leaves_channel_be(issued.order)
            && !self.kept_through_channel(issued)
    }

    /// Whether the hero's channel goes on through an order untouched, as the
    /// server has it: an unqueued cast, while the hero channels, of what Dota
    /// marks `DONT_CANCEL_CHANNEL` (a second click on the Twin Gate being
    /// warped through). Such an order is neither kept back nor forgets one
    /// kept back.
    pub(crate) fn kept_through_channel(&self, issued: &IssuedOrder) -> bool {
        let for_my_hero = issued.unit.is_none() || issued.unit == self.my_hero();
        if issued.queue || !for_my_hero {
            return false;
        }
        let Some(view) = self.view() else {
            return false;
        };
        let Some(hero) = self.my_hero().and_then(|id| view.unit(id)) else {
            return false;
        };
        if hero.statuses.bits & StatusFlags::CHANNELLING == 0 {
            return false;
        }
        let ability = match issued.order {
            Order::Cast { slot, .. } => hero.abilities.get(usize::from(slot.0)).map(|held| held.id),
            // A click on a unit casts the hidden ability its kind names, as
            // `interaction_at` has it on the server.
            Order::Move {
                target: Target::Unit(at),
            }
            | Order::Attack {
                target: Target::Unit(at),
            } => view.unit(at).and_then(|mark| {
                let id = dotaoss_core::kind_def(mark.kind).interact?;
                let own = mark.team == hero.team;
                dotaoss_core::ability_def(id)?
                    .targets
                    .takes(mark.kind, own)
                    .then_some(id)
            }),
            _ => None,
        };
        ability
            .and_then(dotaoss_core::ability_def)
            .is_some_and(|def| def.dont_cancel_channel())
    }

    /// Whether a cast or a use leaves a channel be, as the server has it: one that ignores
    /// channels, Smoke Screen while Tricks of the Trade runs, and any other spell while a
    /// Scepter-holding Lich channels Sinister Gaze. An immediate one breaks a channel it does
    /// not ignore.
    pub(crate) fn leaves_channel_be(&self, order: Order) -> bool {
        use dotaoss_proto::{AbilityId, EffectId};
        let Some(hero) = self.view().and_then(|view| view.unit(self.my_hero()?)) else {
            return false;
        };
        let channel = hero.channel.map(|channel| channel.ability);
        let oblivion_drain = channel == Some(AbilityId::LIFE_DRAIN)
            && !hero
                .effects
                .iter()
                .any(|e| matches!(e.id, EffectId::BROKEN | EffectId::ILLUSION))
            && (hero
                .hero
                .and_then(dotaoss_core::hero_def)
                .and_then(|def| def.innate)
                == Some(AbilityId::OBLIVION_SAVANT)
                || hero.abilities.iter().any(|a| {
                    a.id == AbilityId::OBLIVION_SAVANT && a.level.is_some_and(|level| level > 0)
                }));
        match order {
            Order::Cast { slot, .. } => {
                let Some(id) = hero.abilities.get(usize::from(slot.0)).map(|held| held.id) else {
                    return false;
                };
                let tricks = id == AbilityId::SMOKE_SCREEN
                    && hero
                        .effects
                        .iter()
                        .any(|effect| effect.id == EffectId::RIKI_TRICKS_OF_THE_TRADE_PHASE);
                let scepter = self
                    .my_slot
                    .and_then(|slot| self.player(slot))
                    .and_then(|player| player.scepter_active)
                    == Some(true);
                let scepter_gaze = channel == Some(AbilityId::SINISTER_GAZE)
                    && id != AbilityId::SINISTER_GAZE
                    && scepter;
                tricks
                    || scepter_gaze
                    || (oblivion_drain && id != AbilityId::LIFE_DRAIN)
                    || dotaoss_core::ability_def(id).is_some_and(|def| def.ignores_channel())
            }
            Order::Use { slot, .. } => {
                let item = if slot == dotaoss_proto::ItemSlot::NEUTRAL {
                    hero.neutral.map(|eq| eq.artifact)
                } else {
                    crate::orders::item_in(hero, slot).map(|held| held.id)
                };
                oblivion_drain
                    || item
                        .and_then(dotaoss_core::item_def)
                        .is_some_and(|def| def.ignores_channel)
            }
            _ => false,
        }
    }

    /// Carries out the order kept back, once the channel is over.
    pub(crate) fn release_held_order(&mut self) {
        if self.held_order.is_none() || self.channel_holds_orders() {
            return;
        }
        if let Some(held) = self.held_order.take() {
            let queueing = std::mem::take(&mut self.queueing);
            self.send_order_to(held.unit, held.order);
            self.queueing = queueing;
        }
    }
}
