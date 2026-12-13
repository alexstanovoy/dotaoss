//! Shop access: the footprints of Dota's secret-shop trigger volumes.

use dotaoss_proto::{Fixed, ShopZoneView, Vec2};

use dotaoss_proto::MatchRules;

use crate::{MapDef, ShopAccess, rules, segment_distance_squared};

/// A shopkeeper and the counter-clockwise footprint of its trigger volume.
#[derive(Clone, Copy, Debug)]
pub struct ShopZone {
    pub pos: Vec2,
    pub corners: &'static [Vec2],
}

impl ShopZone {
    pub fn view(&self) -> ShopZoneView {
        ShopZoneView {
            pos: self.pos,
            corners: self.corners.to_vec(),
        }
    }
}

/// Shop geometry from a built-in map or validated match description.
pub trait ShopGeometry {
    fn shop_fountains(&self) -> [Vec2; 2];
    fn shop_range(&self) -> i32;
    /// Whether every shop is in range of every unit everywhere (`MatchRules::easy_buy`).
    fn easy_buy(&self) -> bool;
    fn secret_shop_corners(&self) -> impl Iterator<Item = &[Vec2]>;
    /// The home shops' volumes, where a unit reaches its stash.
    fn home_shop_corners(&self) -> impl Iterator<Item = &[Vec2]> {
        std::iter::empty()
    }
}

/// Map geometry paired with the shop rules of a match.
#[derive(Clone, Copy, Debug)]
pub struct MapShop<'a> {
    pub map: &'a MapDef,
    pub shop_range: i32,
    pub easy_buy: bool,
}

impl<'a> MapShop<'a> {
    #[inline]
    pub const fn new(map: &'a MapDef, rules: &MatchRules) -> Self {
        Self {
            map,
            shop_range: rules.shop_range,
            easy_buy: rules.easy_buy,
        }
    }
}

impl ShopGeometry for MapShop<'_> {
    fn shop_fountains(&self) -> [Vec2; 2] {
        self.map.fountains
    }
    fn shop_range(&self) -> i32 {
        self.shop_range
    }
    fn easy_buy(&self) -> bool {
        self.easy_buy
    }
    fn secret_shop_corners(&self) -> impl Iterator<Item = &[Vec2]> {
        self.map.secret_shops.iter().map(|shop| shop.corners)
    }
    fn home_shop_corners(&self) -> impl Iterator<Item = &[Vec2]> {
        self.map.home_shops.iter().map(|zone| zone.corners)
    }
}

/// A carrier touches a shop if its hull overlaps the trigger's footprint.
pub fn shop_zone_touches(corners: &[Vec2], pos: Vec2, bound: Fixed) -> bool {
    if corners.len() < 3 || corners.len() > dotaoss_proto::MAX_SHOP_ZONE_CORNERS || bound.raw < 0 {
        return false;
    }
    let edges = || (0..corners.len()).map(|at| (corners[at], corners[(at + 1) % corners.len()]));
    edges().all(|(a, b)| cross(a, b, pos) >= 0)
        || edges().any(|(a, b)| segment_distance_squared(pos, a, b) <= bound.squared_raw())
}

/// A strict convex counter-clockwise footprint, without repeated corners.
pub const fn shop_zone_is_convex(corners: &[Vec2]) -> bool {
    if corners.len() < 3 || corners.len() > dotaoss_proto::MAX_SHOP_ZONE_CORNERS {
        return false;
    }
    let mut at = 0;
    while at < corners.len() {
        if cross(
            corners[at],
            corners[(at + 1) % corners.len()],
            corners[(at + 2) % corners.len()],
        ) <= 0
        {
            return false;
        }
        let mut point = 0;
        while point < corners.len() {
            if cross(
                corners[at],
                corners[(at + 1) % corners.len()],
                corners[point],
            ) < 0
            {
                return false;
            }
            point += 1;
        }
        at += 1;
    }
    true
}

const fn cross(a: Vec2, b: Vec2, p: Vec2) -> i128 {
    (b.x.raw as i128 - a.x.raw as i128) * (p.y.raw as i128 - a.y.raw as i128)
        - (b.y.raw as i128 - a.y.raw as i128) * (p.x.raw as i128 - a.x.raw as i128)
}

/// Whether a unit touches a secret shop: anywhere, when every shop is in range.
pub fn at_secret_shop(map: &impl ShopGeometry, pos: Vec2, bound: Fixed) -> bool {
    map.easy_buy()
        || map
            .secret_shop_corners()
            .any(|corners| shop_zone_touches(corners, pos, bound))
}

pub fn shop_access(map: &impl ShopGeometry, pos: Vec2, bound: Fixed) -> ShopAccess {
    ShopAccess {
        base: reaches_stash(map, pos, bound),
        secret: at_secret_shop(map, pos, bound),
    }
}

/// A courier uses the authored shop trigger for both purchases and stash access.
pub fn courier_shop_access(map: &impl ShopGeometry, pos: Vec2, bound: Fixed) -> ShopAccess {
    ShopAccess {
        base: reaches_stash(map, pos, bound),
        secret: at_secret_shop(map, pos, bound),
    }
}

/// Home-shop contact gives inventory delivery and access to the buyer's stash: anywhere, when
/// every shop is in range.
///
/// Otherwise a `shop_range` wider than the default `rules::SHOP_RANGE` is a radius around each
/// fountain; the default is the authored `trigger_shop` convex polygons (`DOTA_HOME_SHOPS` /
/// `DEMO_HOME_SHOPS`).
pub fn reaches_stash(map: &impl ShopGeometry, pos: Vec2, bound: Fixed) -> bool {
    if map.easy_buy() {
        return true;
    }
    if map.shop_range() > rules::SHOP_RANGE {
        return map
            .shop_fountains()
            .into_iter()
            .any(|fountain| pos.within(fountain, rules::units(map.shop_range())));
    }
    let mut volumes = map.home_shop_corners().peekable();
    if volumes.peek().is_none() {
        return map
            .shop_fountains()
            .into_iter()
            .any(|fountain| pos.within(fountain, rules::units(map.shop_range())));
    }
    volumes.any(|corners| shop_zone_touches(corners, pos, bound))
}

pub(crate) const fn point(x: i32, y: i32) -> Vec2 {
    Vec2 {
        x: Fixed { raw: x },
        y: Fixed { raw: y },
    }
}

pub use crate::map_data::DOTA_SECRET_SHOPS;

const _: () = {
    assert!(DOTA_SECRET_SHOPS.len() <= dotaoss_proto::MAX_SECRET_SHOPS);
    let mut at = 0;
    while at < DOTA_SECRET_SHOPS.len() {
        assert!(DOTA_SECRET_SHOPS[at].corners.len() <= dotaoss_proto::MAX_SHOP_ZONE_CORNERS);
        assert!(shop_zone_is_convex(DOTA_SECRET_SHOPS[at].corners));
        at += 1;
    }
};

/// Every base and secret shop grants the backpack exemption.
pub fn at_any_shop(map: &impl ShopGeometry, pos: Vec2, bound: Fixed) -> bool {
    reaches_stash(map, pos, bound) || at_secret_shop(map, pos, bound)
}

/// Distance to the nearest secret shopkeeper, zero while the carrier touches a shop.
/// O(secret shops × zone corners), bounded by the map tables. No client state is read.
pub fn distance_from_secret_shop(map: &MapDef, position: Vec2, bound: Fixed) -> Option<i32> {
    if map
        .secret_shops
        .iter()
        .any(|shop| shop_zone_touches(shop.corners, position, bound))
    {
        return Some(0);
    }
    map.secret_shops
        .iter()
        .map(|shop| crate::isqrt64(position.distance_squared(shop.pos)) / 65536)
        .min()
        .map(|distance| distance.min(i64::from(i32::MAX)) as i32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shop_distance_handles_the_full_signed_wire_coordinate_range() {
        let corners = [
            point(0, 0),
            point(65536, 0),
            point(65536, 65536),
            point(0, 65536),
        ];
        for pos in [point(i32::MAX, i32::MAX), point(i32::MIN, i32::MIN)] {
            assert!(!shop_zone_touches(&corners, pos, Fixed::from_int(32)));
        }
        assert_eq!(
            segment_distance_squared(
                point(i32::MAX, i32::MAX),
                point(i32::MIN, i32::MIN),
                point(i32::MIN + 1, i32::MIN)
            ),
            i64::MAX
        );
        assert!(shop_zone_touches(
            &corners,
            point(-1, 1),
            Fixed::from_int(1)
        ));
    }
}
