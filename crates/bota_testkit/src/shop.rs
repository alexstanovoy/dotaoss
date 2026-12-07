//! Shop, fountain, courier, loot, gold, and item-wait helpers on [`TestServer`].
//!
//! Strictly protocol-only and tick-rate-agnostic (`Duration` throughout).

use std::time::Duration;

use bota_proto::{AbilityId, Cheat, EntityId, Fixed, ItemId, ModifierSpec, Team, Vec2};

use crate::{IntoItem, OrderReceipt, SeatHandle, TestServer, UnitHandle};

/// Resolves a catalogued Dota item key (`"item_..."`) into its wire [`ItemId`].
#[track_caller]
#[must_use]
pub fn item(key: &str) -> ItemId {
    bota_core::item_by_key(key)
        .unwrap_or_else(|| panic!("bota_testkit: unknown catalogued item key '{key}'"))
}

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
        if team == Team::Radiant {
            f + Vec2::from_ints(350, 350)
        } else {
            f + Vec2::from_ints(-350, -350)
        }
    }

    /// Centroid coordinate inside `team`'s nearest secret shop zone from wire match statics.
    #[must_use]
    pub fn secret_shop_pos(&self, team: Team) -> Vec2 {
        let statics = self.sessions[0].statics();
        let fountain = self.fountain_pos(team);
        let zone = statics
            .secret_shops()
            .iter()
            .min_by_key(|z| zone_centroid(&z.corners).distance_squared(fountain))
            .expect("map has secret shops");
        zone_centroid(&zone.corners)
    }

    /// Panicking convenience accessor for `seat`'s standing courier.
    #[track_caller]
    #[must_use]
    pub fn courier_unit(&self, seat: SeatHandle) -> UnitHandle {
        self.courier(seat).unwrap_or_else(|| {
            panic!(
                "bota_testkit: seat {} has no standing courier",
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

    /// Waits up to `timeout` for `seat`'s hero to carry `item`.
    #[track_caller]
    pub fn wait_for_item(&mut self, seat: SeatHandle, item: impl IntoItem, timeout: Duration) {
        let want = item.resolve_item();
        self.wait_until(
            timeout,
            &format!("seat {} gains item {want:?}", seat.index()),
            |s| s.try_view(seat).is_some_and(|u| u.has_item(want)),
        );
    }

    /// Waits up to `timeout` for `seat`'s hero to no longer carry `item`.
    #[track_caller]
    pub fn wait_for_item_gone(&mut self, seat: SeatHandle, item: impl IntoItem, timeout: Duration) {
        let want = item.resolve_item();
        self.wait_until(
            timeout,
            &format!("seat {} loses item {want:?}", seat.index()),
            |s| s.try_view(seat).is_none_or(|u| !u.has_item(want)),
        );
    }

    /// Waits up to `timeout` for `item` on `seat` to have zero cooldown and zero mute.
    #[track_caller]
    pub fn wait_for_item_ready(
        &mut self,
        seat: SeatHandle,
        item: impl IntoItem,
        timeout: Duration,
    ) {
        let want = item.resolve_item();
        self.wait_until(
            timeout,
            &format!("seat {} item {want:?} becomes ready", seat.index()),
            |s| s.try_view(seat).is_some_and(|u| u.item_ready(want)),
        );
    }

    /// Waits up to `timeout` for `item` on `seat` to finish its backpack mute.
    #[track_caller]
    pub fn wait_for_item_unmuted(
        &mut self,
        seat: SeatHandle,
        item: impl IntoItem,
        timeout: Duration,
    ) {
        let want = item.resolve_item();
        self.wait_until(
            timeout,
            &format!("seat {} item {want:?} unmutes", seat.index()),
            |s| {
                s.try_view(seat)
                    .is_some_and(|u| u.try_item(want).is_some_and(|v| v.mute_left == 0))
            },
        );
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
        let cur_total = self.player(seat).gold();
        let cur_rel = self.player(seat).reliable_gold.unwrap_or(0);
        let cur_unrel = cur_total.saturating_sub(cur_rel);
        let delta = amount.saturating_sub(cur_unrel);
        if delta != 0 {
            self.hero(seat).cheat(Cheat::Gold { amount: delta });
        }
    }

    /// Grants at least `min_reliable` reliable gold to `seat` strictly via post-horn passive
    /// income (accelerated via [`ModifierSpec::gold_income`] while waiting, then cleared).
    #[track_caller]
    pub fn grant_reliable_gold(&mut self, seat: SeatHandle, min_reliable: i32) {
        if self.player(seat).reliable_gold.unwrap_or(0) >= min_reliable {
            return;
        }
        self.start_game();
        let boost = ModifierSpec {
            gold_income: ModifierSpec::MAX_SCALE,
            ..ModifierSpec::NOMINAL
        };
        let missing = (min_reliable - self.player(seat).reliable_gold.unwrap_or(0)).max(0);
        let budget = Duration::from_millis(u64::try_from(missing).unwrap_or(0) * 800 + 30_000);
        self.hero(seat).apply_modifier(seat, boost, budget);
        self.wait_until(budget, "seat accrues passive reliable gold", |s| {
            s.player(seat).reliable_gold.unwrap_or(0) >= min_reliable
        });
        self.hero(seat).clear_modifiers(seat);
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
