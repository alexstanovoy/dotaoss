//! Purchase validation from received inventory, public shops and core recipes.

use bota_client_core::IssuedOrder;
use bota_core::{PurchaseCarrier, Shelf};
use bota_proto::{Order, UnitKind, UnitView};

use super::{
    context::{ApiContext, register_units},
    globals::string,
    *,
};

mod projection;
pub(crate) use projection::Projection;

/// The unit a script buys through: the shops it touches and the bag it carries decide the purchase.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Buyer {
    Hero,
    Courier,
    DeadCourier,
}

/// Purchase result codes from Dota's bot API.
#[derive(Clone, Copy)]
#[repr(i16)]
enum Purchase {
    Success = -1,
    OutOfStock = 82,
    Disallowed = 78,
    ForeignCourier = 68,
    InsufficientGold = 63,
    NotAtSecretShop = 62,
    InvalidName = 33,
}

pub(super) fn install(lua: &mut Lua, context: &ApiContext) -> Result<(), BindingError> {
    register_units(
        lua,
        context,
        &[
            ("ActionImmediate_PurchaseItem", purchase),
            ("Action_PurchaseItem", purchase),
        ],
    )?;
    let methods = context
        .state
        .borrow()
        .unit_methods
        .expect("installed unit methods");
    let callback = lua
        .vm()
        .raw_get_field(methods, b"ActionImmediate_PurchaseItem")?;
    lua.pin(callback)?;
    context.state.borrow_mut().host_purchase = Some(callback);
    Ok(())
}

fn purchase(context: &ApiContext, vm: &mut Vm, args: Args) -> Result<usize, LuaError> {
    let unit = context.receiver(vm, args)?;
    let mut state = context.state.borrow_mut();
    let Some(slot) = state.current_slot else {
        return Err(vm.error("action requires the active bot"));
    };
    let snapshot = state.snapshot(vm)?;
    let buyer = if state.own_id() == Some(unit) {
        Buyer::Hero
    } else {
        vm.charge_fuel(4 + snapshot.units.len() as u64 + snapshot.players.len() as u64)?;
        if state.controller_body(unit) == Some(1) {
            Buyer::Courier
        } else if state.workshop_layout && state.is_own_dead_courier(slot, unit) {
            Buyer::DeadCourier
        } else if state.workshop_layout
            && (state.ally_courier_last_seen(unit).is_some()
                || state.visible_unit(unit).is_some_and(|known| {
                    known.unit.kind == UnitKind::Courier && known.unit.team == state.team
                }))
        {
            // Dota 7.42a rejects purchase through another seat's courier, including GetCourier(0).
            return vm.results(&[Value::Number(f64::from(Purchase::ForeignCourier as i16))]);
        } else {
            return Err(vm.error("action requires the active bot"));
        }
    };
    let build_cost = if state.purchases.is_none() {
        let team_players = snapshot
            .players
            .iter()
            .filter(|player| player.team == snapshot.team)
            .count() as u64;
        64 + team_players * (snapshot.units.len() as u64 + 32) + snapshot.stock.len() as u64 * 2
    } else {
        0
    };
    // Price recipe expansion, berth planning, and stock scan upfront on every branch.
    vm.charge_fuel(
        256 + crate::catalogue_keys::ITEM_LOOKUP_FUEL
            + snapshot.stock.len() as u64 * 2
            + build_cost,
    )?;
    let key = string(vm, args, 1)?;
    let item = crate::catalogue_keys::item_by_key(key);
    let Some(item) = item else {
        return vm.results(&[Value::Number(f64::from(Purchase::InvalidName as i16))]);
    };
    if state.purchases.is_none() {
        let observed = Projection::observed(snapshot);
        state.purchases = Some(observed);
    }
    let snapshot = state
        .snapshot
        .as_ref()
        .expect("checked snapshot remains present");
    let planned = state
        .purchases
        .as_ref()
        .expect("initialized projection")
        .plan_buy(snapshot, slot, item, buyer);
    let result = match planned {
        Err(code) => code,
        Ok(plan) => {
            let order = match buyer {
                Buyer::Courier => IssuedOrder::courier(unit, Order::Buy { item }),
                Buyer::Hero | Buyer::DeadCourier => IssuedOrder::hero(Order::Buy { item }),
            };
            state.order(vm, order)?;
            state
                .purchases
                .as_mut()
                .expect("initialized projection")
                .commit_buy(slot, plan)
        }
    };
    vm.results(&[Value::Number(f64::from(result as i16))])
}

/// What a unit may buy from where it stands, by the world's shop rules: a hero at either base
/// shop or a secret shop, a courier within its authored home-shop trigger or a secret shop.
fn carrier<'a>(
    map: &bota_core::MapDef,
    rules: &bota_proto::MatchRules,
    unit: &'a UnitView,
) -> PurchaseCarrier<'a, bota_proto::ItemView> {
    let shop = bota_core::MapShop::new(map, rules);
    PurchaseCarrier {
        bag: Shelf {
            slots: &unit.items,
            town_portal: (unit.kind == UnitKind::Hero).then_some(&unit.town_portal),
            combines: true,
        },
        shops: if unit.kind == UnitKind::Courier {
            bota_core::courier_shop_access(&shop, unit.pos, unit.bound)
        } else {
            bota_core::shop_access(&shop, unit.pos, unit.bound)
        },
    }
}

#[cfg(test)]
mod tests {
    use super::carrier;
    use crate::test_support as support;
    use bota_proto::{Fixed, Team, UnitKind, Vec2};

    #[test]
    fn a_hero_buys_at_either_base_and_a_courier_at_its_home_trigger() {
        let (_, sessions) = support::local(&[Team::Radiant, Team::Dire]);
        let map = bota_core::map_of(sessions[0].statics().metadata().map);
        let rules = sessions[0].statics().metadata().rules;
        let shop_range = rules.shop_range;
        let shop = bota_core::MapShop::new(map, &rules);
        let mut hero = sessions[0].own_hero().expect("own hero").clone();
        hero.pos = bota_core::fountain_pos(map, Team::Dire);
        assert!(
            carrier(map, &rules, &hero).shops.base,
            "the other side's base shop serves a hero"
        );
        let fountain = bota_core::fountain_pos(map, Team::Radiant);
        let trigger_only = Vec2::from_ints(2800, 3400);
        assert!(!trigger_only.within(fountain, Fixed::from_int(shop_range)));
        let mut courier = hero;
        courier.kind = UnitKind::Courier;
        courier.pos = trigger_only;
        assert_eq!(
            carrier(map, &rules, &courier).shops.base,
            bota_core::reaches_stash(&shop, courier.pos, courier.bound),
            "a courier's shop is its authored home trigger"
        );
        assert!(carrier(map, &rules, &courier).shops.base);
    }
}
