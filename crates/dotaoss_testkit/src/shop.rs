//! Shop, fountain, courier, loot, gold, and item-wait helpers on [`TestServer`].
//!
//! Strictly protocol-only and tick-rate-agnostic (`Duration` throughout).

use std::time::Duration;

use dotaoss_proto::{AbilityId, Cheat, EntityId, Fixed, Team, Vec2};

use crate::{IntoItem, OrderReceipt, SeatHandle, TestServer, UnitHandle};

impl TestServer {
    /// Fountain coordinate for `team` from wire match statics.
    #[must_use]
    pub fn fountain_pos(&self, team: Team) -> Vec2 {
        self.map_fountains()[usize::from(team == Team::Dire)]
    }

    /// Open-ground standing position inside `team`'s home fountain/shop area.
    #[must_use]
    pub fn fountain_stand_pos(&self, team: Team) -> Vec2 {
        let f = self.fountain_pos(team);
        let d = if team == Team::Radiant { 350 } else { -350 };
        f + Vec2::from_ints(d, d)
    }

    /// Centroid coordinate inside `team`'s nearest secret shop zone from wire match statics.
    #[must_use]
    pub fn secret_shop_pos(&self, team: Team) -> Vec2 {
        let fountain = self.fountain_pos(team);
        let zone = self
            .geometry
            .secret_shops()
            .iter()
            .min_by_key(|z| zone_centroid(z.corners).distance_squared(fountain))
            .expect("map has secret shops");
        zone_centroid(zone.corners)
    }

    /// Panicking convenience accessor for `seat`'s standing courier.
    #[track_caller]
    #[must_use]
    pub fn courier_unit(&self, seat: SeatHandle) -> UnitHandle {
        self.courier(seat).unwrap_or_else(|| {
            panic!(
                "dotaoss_testkit: seat {} has no standing courier",
                seat.index()
            )
        })
    }

    /// Finds the first visible ground loot [`EntityId`] of `item` in `seat`'s view.
    #[must_use]
    pub fn loot_id(&self, seat: SeatHandle, item: impl IntoItem) -> Option<EntityId> {
        self.view_of(seat).loot_of(item).map(|l| l.id)
    }

    /// Orders `seat`'s courier to cast a courier ability.
    #[track_caller]
    pub fn courier_cast(&mut self, seat: SeatHandle, ability: AbilityId) -> OrderReceipt<'_> {
        let cour = self.courier_unit(seat);
        self.unit(cour).cast(ability)
    }

    #[track_caller]
    fn wait_item_state(
        &mut self,
        seat: SeatHandle,
        item: impl IntoItem,
        timeout: Duration,
        verb: &str,
        pred: impl Fn(Option<crate::HeroSnap<'_>>, dotaoss_proto::ItemId) -> bool,
    ) {
        let want = item.resolve_item();
        self.wait_until(
            timeout,
            &format!("seat {} {verb} {want:?}", seat.index()),
            |s| pred(s.try_view(seat), want),
        );
    }

    #[track_caller]
    pub fn wait_for_item(&mut self, seat: SeatHandle, item: impl IntoItem, timeout: Duration) {
        self.wait_item_state(seat, item, timeout, "gains item", |v, id| {
            v.is_some_and(|u| u.has_item(id))
        });
    }

    #[track_caller]
    pub fn wait_for_item_gone(&mut self, seat: SeatHandle, item: impl IntoItem, timeout: Duration) {
        self.wait_item_state(seat, item, timeout, "loses item", |v, id| {
            v.is_none_or(|u| !u.has_item(id))
        });
    }

    #[track_caller]
    pub fn wait_for_item_ready(
        &mut self,
        seat: SeatHandle,
        item: impl IntoItem,
        timeout: Duration,
    ) {
        self.wait_item_state(seat, item, timeout, "item ready", |v, id| {
            v.is_some_and(|u| u.item_ready(id))
        });
    }

    #[track_caller]
    pub fn wait_for_item_unmuted(
        &mut self,
        seat: SeatHandle,
        item: impl IntoItem,
        timeout: Duration,
    ) {
        self.wait_item_state(seat, item, timeout, "item unmuted", |v, id| {
            v.is_some_and(|u| u.try_item(id).is_some_and(|i| i.mute_left().is_zero()))
        });
    }

    /// Waits up to `timeout` for `seat`'s courier to respawn and appear on the map.
    #[track_caller]
    pub fn wait_for_courier_respawn(&mut self, seat: SeatHandle, timeout: Duration) -> UnitHandle {
        self.wait_until(
            timeout,
            &format!("seat {} courier respawns", seat.index()),
            |s| s.courier(seat).is_some(),
        );
        self.courier_unit(seat)
    }

    /// Waits up to `timeout` for a ground loot entity of `item` to appear in `seat`'s view.
    #[track_caller]
    pub fn wait_for_loot(
        &mut self,
        seat: SeatHandle,
        item: impl IntoItem,
        timeout: Duration,
    ) -> EntityId {
        let want = item.resolve_item();
        self.wait_until(
            timeout,
            &format!("loot {want:?} visible to seat {}", seat.index()),
            |s| s.loot_id(seat, want).is_some(),
        );
        self.loot_id(seat, want).expect("loot appeared")
    }

    /// Sets `seat`'s unreliable gold to exact `amount` via [`Cheat::Gold`], preserving reliable gold.
    #[track_caller]
    pub fn set_unreliable_gold(&mut self, seat: SeatHandle, amount: i32) {
        let cur_unrel = self
            .player(seat)
            .gold()
            .saturating_sub(self.player(seat).as_view().reliable_gold().unwrap_or(0));
        let delta = amount.saturating_sub(cur_unrel);
        if delta != 0 {
            self.hero(seat).cheat(Cheat::Gold {
                amount: dotaoss_proto::CheatGold::new(delta).expect("gold delta within bounds"),
            });
        }
    }

    /// Ensures `seat` holds at least `min_reliable` reliable gold immediately via
    /// [`Cheat::ReliableGold`], preserving unreliable gold and elapsed clock.
    #[track_caller]
    pub fn grant_reliable_gold(&mut self, seat: SeatHandle, min_reliable: i32) {
        let cur = self.player(seat).as_view().reliable_gold().unwrap_or(0);
        let delta = min_reliable.saturating_sub(cur);
        if delta > 0 {
            self.hero(seat).cheat(Cheat::ReliableGold {
                amount: dotaoss_proto::CheatGold::new(delta)
                    .expect("reliable gold delta within bounds"),
            });
        }
    }
}

fn zone_centroid(corners: &[Vec2]) -> Vec2 {
    assert!(!corners.is_empty(), "shop zone has corners");
    let n = i64::try_from(corners.len()).expect("corner count fits i64");
    let sx: i64 = corners.iter().map(|c| i64::from(c.x.raw)).sum();
    let sy: i64 = corners.iter().map(|c| i64::from(c.y.raw)).sum();
    Vec2 {
        x: Fixed {
            raw: (sx / n) as i32,
        },
        y: Fixed {
            raw: (sy / n) as i32,
        },
    }
}
