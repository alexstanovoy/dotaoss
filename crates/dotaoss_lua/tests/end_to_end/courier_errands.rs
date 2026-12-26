//! A bot sends its courier to the secret shop, calls it back, and sends it again to buy what no other shop sells.
use crate::support;
use dotaoss_bot_sdk::BotSession;
use dotaoss_core::{DOTA_ID, rules::TICKS_PER_SECOND};
use dotaoss_lua::{LuaTeam, ScriptKind};
use dotaoss_proto::{SlotId, Team, Vec2};
use dotaoss_world::local::LocalMatch;

/// Gives its courier the errand of the turn, if ERRANDS has one. From the turn SHOPS on it tells the courier on every
/// turn to fly to the secret shop, as scripts do, until it is there and buys.
const SHOPPER: &str = r#"
local function Scout(bot, courier)
    courier:Action_MoveToLocation(courier:GetLocation() + Vector(1500, 1500, 0))
end
local function ToSecretShop(bot, courier)
    assert(bot:ActionImmediate_Courier(courier, COURIER_ACTION_SECRET_SHOP))
end
local function CallBack(bot, courier)
    assert(bot:ActionImmediate_Courier(courier, COURIER_ACTION_RETURN_STASH_ITEMS))
end
local ERRANDS, SHOPS = PLAN
local turn, bought = 0, false
function Think()
    turn = turn + 1
    local bot = GetBot()
    local courier = GetCourier(0)
    if ERRANDS[turn] ~= nil then ERRANDS[turn](bot, courier) end
    if turn < SHOPS or bought then return end
    if courier:DistanceFromSecretShop() == 0 then
        assert(IsItemPurchasedFromSecretShop("item_void_stone"))
        assert(courier:ActionImmediate_PurchaseItem("item_void_stone") == PURCHASE_ITEM_SUCCESS)
        bought = true
    else
        ToSecretShop(bot, courier)
    end
end
"#;

/// Longer than a courier needs from its home to the secret shop.
const FLIGHT_TICKS: u32 = 60 * TICKS_PER_SECOND;

struct Shopping {
    local: LocalMatch,
    sessions: Vec<BotSession>,
    teams: [LuaTeam; 1],
}

impl Shopping {
    /// A bot with these errands for its courier, each a turn and a function of the script, that goes shopping on the
    /// turn `shops`.
    fn new(errands: &[(u32, &str)], shops: u32) -> Self {
        let (mut local, mut sessions) =
            support::local_with_cheats(&[Team::Radiant, Team::Dire], DOTA_ID);
        support::set_gold(&mut local, &mut sessions, 0, 2_000);
        let errands: String = errands
            .iter()
            .map(|(turn, errand)| format!("[{turn}] = {errand}, "))
            .collect();
        let script = SHOPPER.replace("PLAN", &format!("{{{errands}}}, {shops}"));
        let mut lua = support::sf_team();
        let seat = SlotId::of::<0>();
        lua.add_script(seat, ScriptKind::Takeover, "shopper", script.as_bytes())
            .expect("script");
        let teams = [lua];
        Self {
            local,
            sessions,
            teams,
        }
    }

    fn play(&mut self, turns: u32) {
        for _ in 0..turns {
            support::play_tick(&mut self.local, &mut self.sessions, &mut self.teams);
        }
    }

    fn courier(&self) -> Vec2 {
        self.sessions[0].own_courier().expect("a courier").pos
    }

    fn gold(&self) -> i32 {
        let player = self.sessions[0].own_player().expect("a player");
        player.gold().expect("own gold")
    }

    /// Plays on until the courier holds what it was sent for, and checks that it bought it at the secret shop.
    #[track_caller]
    fn assert_buys_at_secret_shop(&mut self) {
        let void_stone = dotaoss_core::item_by_key("item_void_stone").expect("an item");
        for _ in 0..FLIGHT_TICKS {
            let gold = self.gold();
            self.play(1);
            let courier = self.sessions[0].own_courier().expect("a courier");
            let mut items = courier.items.iter().flatten();
            if items.any(|item| item.id == void_stone) {
                let map = self.sessions[0].map();
                let left = dotaoss_core::distance_from_secret_shop(map, courier.pos, courier.bound);
                assert_eq!(left, Some(0), "bought at {:?}", courier.pos);
                assert!(self.gold() < gold, "the stone was paid for");
                return;
            }
        }
        panic!("nothing was bought: the courier is at {:?}", self.courier());
    }
}

#[test]
fn a_courier_called_back_on_its_way_is_sent_to_the_secret_shop_again_and_buys_there() {
    let (called_back, shops) = (3 * TICKS_PER_SECOND, 5 * TICKS_PER_SECOND);
    let errands = [(1, "ToSecretShop"), (called_back, "CallBack")];
    let mut shopping = Shopping::new(&errands, shops);
    let home = shopping.courier();
    shopping.play(called_back - 1);
    let far = shopping.courier().distance_squared(home);
    shopping.play(shops - called_back);
    let near = shopping.courier().distance_squared(home);
    assert!(near < far, "it flies home when it is called back");
    shopping.assert_buys_at_secret_shop();
}

/// Back from an errand the courier looks towards its home, so when it is sent out again it turns round before it leaves.
#[test]
fn a_courier_called_back_before_it_left_home_stays_until_it_is_sent_to_the_secret_shop_again() {
    let (sent, shops) = (8 * TICKS_PER_SECOND, 16 * TICKS_PER_SECOND);
    let errands = [
        (1, "Scout"),
        (TICKS_PER_SECOND, "CallBack"),
        (sent, "ToSecretShop"),
        (sent + 1, "CallBack"),
    ];
    let mut shopping = Shopping::new(&errands, shops);
    let home = shopping.courier();
    shopping.play(TICKS_PER_SECOND);
    assert_ne!(shopping.courier(), home, "it leaves on its first errand");
    shopping.play(sent - 1 - TICKS_PER_SECOND);
    for turn in sent..shops {
        shopping.play(1);
        assert_eq!(shopping.courier(), home, "it left home on turn {turn}");
    }
    shopping.assert_buys_at_secret_shop();
}
