use bota_lua::{BotSeat, LuaTeam, ModuleBank, SCRIPT_LIMITS, TeamTurn};
use bota_proto::{
    AbilityId, HeroId, ItemId, Order, PickPhase, RulePreset, SlotId, StatusFlags, Vec2,
};
use bota_testkit::{DurationExt, Seat, SeatHandle, TestServer, ability, item};

fn workshop(seats: &[SeatHandle], scripts: &[(&str, &str)]) -> LuaTeam {
    let mut modules = ModuleBank::new(SCRIPT_LIMITS);
    modules.prepare_workshop();
    for &(name, source) in scripts {
        modules.insert(name, source.as_bytes()).expect(name);
    }
    let bots: Vec<_> = seats
        .iter()
        .map(|seat| BotSeat {
            slot: SlotId(u8::try_from(seat.index()).expect("seat index")),
            hero: seat.hero(),
        })
        .collect();
    let mut lua = LuaTeam::new(
        seats[0].team(),
        &bots,
        SCRIPT_LIMITS,
        crate::support::DEFAULT_KEYS,
    )
    .expect("team");
    lua.set_modules(modules).expect("modules");
    lua.load_pack().expect("pack");
    lua
}

#[track_caller]
fn think(lua: &mut LuaTeam, server: &TestServer, viewer: SeatHandle) -> TeamTurn {
    let turn = lua.think(server.session(viewer)).expect("think");
    crate::support::assert_ran_clean(&turn);
    turn
}

#[test]
fn ward_dispenser_toggle_state_identifies_the_active_ward() {
    // Dota 7.42a, build 6997: Observer is true and Sentry is false.
    let (mut server, [bot, _]) = TestServer::arena([
        Seat::rad(HeroId::LINA).items(["item_ward_observer", "item_ward_sentry"]),
        Seat::dire(HeroId::KUNKKA),
    ])
    .build();
    let mut lua = workshop(
        &[bot],
        &[(
            "bot_generic",
            r#"
        local observer = true
        function Think()
            local bot = GetBot()
            local disp = bot:GetItemInSlot(bot:FindItemSlot('item_ward_dispenser'))
            assert(disp and disp:GetToggleState() == observer, 'unexpected active ward')
            observer = false
        end
    "#,
        )],
    );
    think(&mut lua, &server, bot);
    server.hero(bot).switch_ward(ItemId::WARD_DISPENSER);
    think(&mut lua, &server, bot);
}

#[test]
fn self_cast_switches_ward_dispenser_without_spending_a_charge() {
    // Dota 7.42a, build 6997: the unit-target cast on the owner switches the ward.
    let (mut server, [bot, _]) = TestServer::arena([
        Seat::rad(HeroId::LINA).items(["item_ward_observer", "item_ward_sentry"]),
        Seat::dire(HeroId::KUNKKA),
    ])
    .build();
    let mut lua = workshop(
        &[bot],
        &[(
            "bot_generic",
            r#"
        function Think()
            local bot = GetBot()
            local disp = bot:GetItemInSlot(bot:FindItemSlot('item_ward_dispenser'))
            bot:Action_UseAbilityOnEntity(disp, bot)
        end
    "#,
        )],
    );
    let turn = think(&mut lua, &server, bot);
    assert_eq!(turn.bots[0].orders.len(), 1, "expected one dispenser order");
    server.step_issued(bot, &turn.bots[0].orders);
    let counts = server
        .session(bot)
        .own_hero()
        .expect("hero")
        .items
        .iter()
        .flatten()
        .find_map(|item| item.dispenser)
        .expect("ward dispenser");
    assert!(counts.sentry_active, "self-cast should select Sentry Ward");
    assert_eq!((counts.observers, counts.sentries), (1, 1));
}

#[test]
fn a_no_target_dispenser_use_leaves_the_active_ward_alone() {
    // Dota 7.42a, build 6997: Action_UseAbility without a target leaves the dispenser alone.
    let (mut server, [bot, _]) = TestServer::arena([
        Seat::rad(HeroId::LINA).items(["item_ward_observer", "item_ward_sentry"]),
        Seat::dire(HeroId::KUNKKA),
    ])
    .build();
    let mut lua = workshop(
        &[bot],
        &[(
            "bot_generic",
            r#"
        function Think()
            local bot = GetBot()
            bot:Action_UseAbility(bot:GetItemInSlot(bot:FindItemSlot('item_ward_dispenser')))
        end
    "#,
        )],
    );
    let turn = think(&mut lua, &server, bot);
    server.step_issued(bot, &turn.bots[0].orders);
    let counts = server
        .session(bot)
        .own_hero()
        .expect("hero")
        .items
        .iter()
        .flatten()
        .find_map(|item| item.dispenser)
        .expect("ward dispenser");
    assert!(!counts.sentry_active);
    assert_eq!((counts.observers, counts.sentries), (1, 1));
}

#[test]
fn require_shares_a_module_that_reads_get_bot_between_teammates() {
    // Dota 7.42a, build 6997: each team runs the module once, using its first caller's GetBot().
    let (server, [first, second, enemy, enemy_ally]) = TestServer::arena([
        Seat::rad(HeroId::TINY),
        Seat::rad(HeroId::LINA),
        Seat::dire(HeroId::KUNKKA),
        Seat::dire(HeroId::SVEN),
    ])
    .build();
    let scripts = [
        (
            "team_util",
            "return { owner = GetBot():GetPlayerID(), visits = 0 }",
        ),
        (
            "bot_generic",
            r#"
            local util = require(GetScriptDirectory() .. '/team_util')
            function Think()
                local pid = GetBot():GetPlayerID()
                local first = GetTeamPlayers(GetTeam())[1]
                assert(util.owner == first, 'module ran with a different seat')
                assert(util.visits == pid - first, 'module table was not shared')
                util.visits = util.visits + 1
            end
        "#,
        ),
    ];
    think(&mut workshop(&[first, second], &scripts), &server, first);
    think(
        &mut workshop(&[enemy, enemy_ally], &scripts),
        &server,
        enemy,
    );
}

#[test]
fn enemy_cooldowns_use_sentinels_without_aborting_the_bot() {
    // Dota 7.42a, build 6997, hides remaining cooldowns on enemy spells and items.
    let (mut server, [bot, opponent]) = TestServer::arena([
        Seat::rad(HeroId::LINA).passive(),
        Seat::dire(HeroId::KUNKKA)
            .passive()
            .learn(ability("kunkka_torrent"), 1)
            .item(ItemId::BLINK_DAGGER),
    ])
    .build();
    let target = server.session(bot).own_hero().expect("hero").pos;
    server
        .hero(opponent)
        .cast_on(ability("kunkka_torrent"), target)
        .until_completed();
    let mut lua = workshop(
        &[bot],
        &[(
            "bot_generic",
            r#"
        function Think()
            local enemy = GetUnitList(UNIT_LIST_ENEMY_HEROES)[1]
            local torrent = enemy:GetAbilityByName('kunkka_torrent')
            local blink = enemy:GetItemInSlot(enemy:FindItemSlot('item_blink'))
            for _, spell in ipairs({assert(torrent), assert(blink)}) do
                assert(spell:GetCooldownTimeRemaining() == -1, spell:GetName())
                assert(spell:IsCooldownReady() == false, spell:GetName())
                assert(type(spell:IsFullyCastable()) == 'boolean', spell:GetName())
            end
        end
    "#,
        )],
    );
    think(&mut lua, &server, bot);
}

#[test]
fn a_nonfinite_mode_desire_leaves_other_modes_running() {
    // Dota 7.42a, build 6997: a NaN push desire leaves the laning Think running.
    let (server, [bot, _]) = TestServer::arena_duel(HeroId::HUSKAR, HeroId::KUNKKA);
    let mut lua = workshop(
        &[bot],
        &[
            (
                "mode_push_tower_top_generic",
                "function GetDesire() return 0 / 0 end",
            ),
            (
                "mode_laning_generic",
                r#"
            function GetDesire() return 1 end
            function Think() GetBot():Action_MoveToLocation(Vector(-300, -200, 0)) end
        "#,
            ),
        ],
    );
    let turn = think(&mut lua, &server, bot);
    assert!(
        turn.bots[0]
            .orders
            .iter()
            .any(|order| matches!(order.order, Order::Move { .. }))
    );
}

#[test]
fn a_takeover_think_suppresses_modes_and_ability_item_usage_but_keeps_item_purchase() {
    // Dota 7.42a, build 6997: a hero takeover and its item purchase script run together.
    let (mut server, [bot, _]) = TestServer::fountain_duel(HeroId::TINY, HeroId::KUNKKA);
    let mut lua = workshop(
        &[bot],
        &[
            (
                "bot_tiny",
                "function Think() GetBot():Action_MoveToLocation(Vector(-4000, -4000, 0)) end",
            ),
            (
                "item_purchase_tiny",
                r#"
            function ItemPurchaseThink()
                assert(GetBot():ActionImmediate_PurchaseItem('item_branches') == PURCHASE_ITEM_SUCCESS)
            end
        "#,
            ),
            (
                "ability_item_usage_tiny",
                r#"
            function AbilityUsageThink() error('ability usage ran') end
            function ItemUsageThink() error('item usage ran') end
            function CourierUsageThink() error('courier usage ran') end
            function BuybackUsageThink() error('buyback usage ran') end
            function AbilityLevelUpThink() error('ability level-up ran') end
        "#,
            ),
            (
                "mode_laning_tiny",
                "function GetDesire() error('mode ran') end",
            ),
        ],
    );
    let turn = think(&mut lua, &server, bot);
    assert!(
        turn.bots[0]
            .orders
            .iter()
            .any(|order| matches!(order.order, Order::Move { .. }))
    );
    server.step_issued(bot, &turn.bots[0].orders);
    server
        .observe(bot)
        .item(ItemId::IRON_BRANCH)
        .has
        .assert_true();
}

#[test]
fn height_levels_increase_downhill() {
    // Dota 7.42a, build 6997: the fountain, base, lane and river read 1 through 4.
    let (server, [bot, _]) = TestServer::arena_duel(HeroId::LINA, HeroId::KUNKKA);
    let mut lua = workshop(
        &[bot],
        &[(
            "bot_generic",
            r#"
        function Think()
            assert(GetHeightLevel(Vector(-7000, -6500, 0)) == 1, 'fountain')
            assert(GetHeightLevel(Vector(-5500, -5000, 0)) == 2, 'base')
            assert(GetHeightLevel(Vector(-1600, -1400, 0)) == 3, 'lane')
            assert(GetHeightLevel(Vector(-400, -200, 0)) == 4, 'river')
        end
    "#,
        )],
    );
    think(&mut lua, &server, bot);
}

#[test]
fn a_bot_can_read_its_moving_teammates_current_action() {
    // Dota 7.42a, build 6997: moving teammate reads MOVE_TO and its queue stays private.
    let (mut server, [moving, bot, _]) = TestServer::arena([
        Seat::rad(HeroId::LINA).passive(),
        Seat::rad(HeroId::BOUNTY_HUNTER).passive(),
        Seat::dire(HeroId::KUNKKA).passive(),
    ])
    .build();
    let origin = server.session(moving).own_hero().expect("hero").pos;
    server
        .hero(moving)
        .move_to(origin + Vec2::from_ints(-600, 0));
    server.wait_until(2.s(), "the teammate starts moving", |server| {
        server
            .session(moving)
            .own_hero()
            .is_some_and(|hero| hero.pos != origin)
    });
    let mut lua = workshop(
        &[bot],
        &[(
            "bot_generic",
            r#"
        function Think()
            local ally = GetTeamMember(1)
            assert(ally:GetCurrentActionType() == BOT_ACTION_TYPE_MOVE_TO, 'teammate move')
            assert(ally:NumQueuedActions() == -1 and ally:GetQueuedActionType(0) == -1)
        end
    "#,
        )],
    );
    think(&mut lua, &server, bot);
}

#[test]
fn the_teleport_modifier_is_visible_during_its_channel() {
    // Dota 7.42a, build 6997: a unit reading a scroll shows modifier_teleporting.
    let (mut server, [bot, _]) = TestServer::fountain_duel(HeroId::LINA, HeroId::KUNKKA);
    server.hero(bot).refresh();
    let mut lua = workshop(
        &[bot],
        &[(
            "bot_generic",
            r#"
        local started = false
        function Think()
            local bot = GetBot()
            local tp = 'modifier_teleporting'
            if not started then
                assert(not bot:HasModifier(tp))
                bot:Action_UseAbilityOnLocation(bot:GetItemInSlot(15), GetTower(TEAM_RADIANT, TOWER_MID_1):GetLocation())
                started = true
                return
            end
            assert(bot:IsChanneling())
            assert(bot:HasModifier(tp), 'active teleport modifier')
            local index = bot:GetModifierByName(tp)
            assert(index >= 0 and bot:GetModifierName(index) == tp)
        end
    "#,
        )],
    );
    let turn = think(&mut lua, &server, bot);
    server.step_issued(bot, &turn.bots[0].orders);
    server.wait_status(bot, StatusFlags::CHANNELLING);
    think(&mut lua, &server, bot);
}

#[test]
fn an_invulnerable_tower_exposes_its_modifier() {
    // Dota 7.42a, build 6997: the T2 is invulnerable while the T1 stands.
    let (server, [bot, _]) = TestServer::fountain_duel(HeroId::LINA, HeroId::KUNKKA);
    let mut lua = workshop(
        &[bot],
        &[(
            "bot_generic",
            r#"
        function Think()
            local tower = GetTower(TEAM_RADIANT, TOWER_MID_2)
            assert(tower:IsInvulnerable())
            local name = 'modifier_invulnerable'
            assert(tower:HasModifier(name), 'protected T2 modifier')
            local index = tower:GetModifierByName(name)
            assert(index >= 0 and tower:GetModifierName(index) == name)
        end
    "#,
        )],
    );
    think(&mut lua, &server, bot);
}

#[test]
fn active_force_staff_push_exposes_its_modifier() {
    let (mut server, [bot, _]) = TestServer::arena([
        Seat::rad(HeroId::LINA).item("item_force_staff").passive(),
        Seat::dire(HeroId::KUNKKA).passive(),
    ])
    .build();
    server.hero(bot).use_item_on("item_force_staff", bot);
    server.wait_until(2.s(), "Force Staff starts pushing", |server| {
        server
            .session(bot)
            .own_hero()
            .is_some_and(|hero| hero.forced.is_some())
    });
    let mut lua = workshop(
        &[bot],
        &[(
            "bot_generic",
            r#"
        function Think()
            local bot = GetBot()
            assert(bot:HasModifier('modifier_item_forcestaff_active'), 'active Force Staff modifier')
        end
    "#,
        )],
    );
    think(&mut lua, &server, bot);
}

#[test]
fn boots_of_travel_expose_the_incoming_teleport_on_the_destination_unit() {
    let (mut server, [traveller, bot, _]) = TestServer::arena([
        Seat::rad(HeroId::TINY)
            .item("item_travel_boots_2")
            .at(Vec2::from_ints(6300, 5000))
            .passive(),
        Seat::rad(HeroId::LINA).passive(),
        Seat::dire(HeroId::KUNKKA).passive(),
    ])
    .build();
    server
        .hero(traveller)
        .refresh()
        .use_item_on("item_tpscroll", bot);
    server.wait_status(traveller, StatusFlags::CHANNELLING);
    let mut lua = workshop(
        &[bot],
        &[(
            "bot_generic",
            r#"
        function Think()
            assert(GetBot():HasModifier('modifier_boots_of_travel_incoming'), 'incoming Boots of Travel modifier')
        end
    "#,
        )],
    );
    think(&mut lua, &server, bot);
}

#[test]
fn both_neutral_slots_are_visible_on_a_visible_enemy() {
    // Dota 7.42a, build 6997: a crafted neutral fills the artifact and enchantment slots.
    let artifact = item("item_chipped_vest");
    let enchantment = item("item_enhancement_brawny");
    let (server, [bot, _]) = TestServer::arena([
        Seat::rad(HeroId::LINA).neutral(1, artifact, Some(enchantment)),
        Seat::dire(HeroId::KUNKKA).neutral(1, artifact, Some(enchantment)),
    ])
    .neutral_items(true)
    .build();
    let mut lua = workshop(
        &[bot],
        &[(
            "bot_generic",
            r#"
        function Think()
            local enemy = GetUnitList(UNIT_LIST_ENEMY_HEROES)[1]
            for _, hero in ipairs({GetBot(), assert(enemy)}) do
                local artifact = hero:GetItemInSlot(16)
                local enchantment = hero:GetItemInSlot(17)
                assert(artifact and artifact:GetName() == 'item_chipped_vest', 'artifact slot')
                assert(enchantment and enchantment:GetName() == 'item_enhancement_brawny', 'enchantment slot')
                assert(hero:FindItemSlot(artifact:GetName()) == 16)
                assert(hero:FindItemSlot(enchantment:GetName()) == 17)
            end
        end
    "#,
        )],
    );
    think(&mut lua, &server, bot);
}

#[test]
fn legacy_courier_purchase_routes_to_the_current_seats_own_courier() {
    let (mut server, [first, bot, _]) = TestServer::builder()
        .arena_defaults()
        .seats([
            Seat::rad(HeroId::TINY),
            Seat::rad(HeroId::LINA),
            Seat::dire(HeroId::KUNKKA),
        ])
        .build();
    let mut lua = workshop(
        &[bot],
        &[(
            "bot_generic",
            r#"
        function Think()
            local courier = GetCourier(0)
            assert(courier ~= GetCourierForPlayer(GetBot():GetPlayerID()))
            assert(courier:ActionImmediate_PurchaseItem('item_branches') == PURCHASE_ITEM_SUCCESS)
        end
    "#,
        )],
    );
    let turn = think(&mut lua, &server, bot);
    let courier = server.courier(bot).expect("own courier");
    assert!(turn.bots[0].orders.iter().any(|order| {
        order.unit == Some(courier.id())
            && order.order
                == Order::Buy {
                    item: ItemId::IRON_BRANCH,
                }
    }));
    let gold = server.player(bot).gold();
    let teammate_gold = server.player(first).gold();
    server.step_issued(bot, &turn.bots[0].orders);
    assert!(server.player(bot).gold() < gold);
    assert_eq!(server.player(first).gold(), teammate_gold);
}

#[test]
fn a_full_courier_delivers_its_cargo_when_the_stash_has_another_item() {
    let (mut server, [bot, _]) = TestServer::arena([
        Seat::rad(HeroId::LINA).gold(2000).passive(),
        Seat::dire(HeroId::KUNKKA).passive(),
    ])
    .build();
    let courier = server.courier(bot).expect("courier");
    let capacity = server.actor_view(courier).as_view().items.len();
    let stash_capacity = server
        .session(bot)
        .own_player()
        .expect("player")
        .stash
        .as_ref()
        .expect("stash")
        .len();
    for loaded in (0..capacity).step_by(stash_capacity) {
        let batch = (capacity - loaded).min(stash_capacity);
        for _ in 0..batch {
            server.hero(bot).buy(ItemId::IRON_BRANCH);
        }
        server.actor(courier).cast(AbilityId::TAKE_STASH);
        server.wait_until(2.s(), "the courier loads its next batch", |server| {
            server
                .actor_view(courier)
                .as_view()
                .items
                .iter()
                .flatten()
                .count()
                == loaded + batch
        });
        server.actor(courier).stop();
    }
    let start = server.actor_view(courier).as_view().pos;
    server.hero(bot).buy(ItemId::IRON_BRANCH);
    assert!(
        server
            .session(bot)
            .own_player()
            .expect("player")
            .stash
            .as_ref()
            .expect("stash")
            .iter()
            .any(Option::is_some)
    );
    assert!(
        server
            .actor_view(courier)
            .as_view()
            .items
            .iter()
            .all(Option::is_some)
    );
    server.actor(courier).cast(AbilityId::TAKE_STASH);
    server.wait_until(3.s(), "the loaded courier leaves on a delivery", |server| {
        server.actor_view(courier).as_view().pos != start
    });
    server.wait_until(50.s(), "the courier hands over its full cargo", |server| {
        server.session(bot).own_hero().is_some_and(|hero| {
            hero.items
                .iter()
                .flatten()
                .filter(|item| item.id == ItemId::IRON_BRANCH)
                .count()
                == capacity
        })
    });
    assert_eq!(
        server
            .session(bot)
            .own_player()
            .expect("player")
            .stash
            .as_ref()
            .expect("stash")
            .iter()
            .flatten()
            .count(),
        1,
        "the extra Branch stays in the stash"
    );
}

#[test]
fn world_bounds_report_the_playable_dota_world() {
    // Dota 7.42a, build 6997: Lua reports the asymmetric engine bounds.
    let (server, [bot, _]) = TestServer::arena_duel(HeroId::LINA, HeroId::KUNKKA);
    let mut lua = workshop(
        &[bot],
        &[(
            "bot_generic",
            r#"
        function Think()
            local w = GetWorldBounds()
            assert(w[1] == -10208 and w[2] == -10720 and w[3] == 10208 and w[4] == 10208)
        end
    "#,
        )],
    );
    think(&mut lua, &server, bot);
}

#[test]
fn an_enemy_heros_net_worth_is_private() {
    // Dota 7.42a, build 6997: net worth is -1 for a visible enemy carrying an item.
    let (server, [bot, _]) = TestServer::arena([
        Seat::rad(HeroId::LINA),
        Seat::dire(HeroId::KUNKKA).item(ItemId::BLINK_DAGGER),
    ])
    .build();
    let mut lua = workshop(
        &[bot],
        &[(
            "bot_generic",
            r#"
        function Think()
            local enemy = GetUnitList(UNIT_LIST_ENEMY_HEROES)[1]
            assert(enemy and enemy:GetItemInSlot(0):GetName() == 'item_blink')
            assert(enemy:GetNetWorth() == -1, 'enemy net worth')
        end
    "#,
        )],
    );
    think(&mut lua, &server, bot);
}

#[test]
fn debug_pause_is_available_to_workshop_scripts() {
    // Dota 7.42a, build 6997: DebugPause is a bot global.
    let (server, [bot, _]) = TestServer::arena_duel(HeroId::LINA, HeroId::KUNKKA);
    let mut lua = workshop(
        &[bot],
        &[(
            "bot_generic",
            r#"
        function Think()
            assert(type(DebugPause) == 'function', 'DebugPause must be callable')
        end
    "#,
        )],
    );
    think(&mut lua, &server, bot);
}

#[test]
fn all_pick_accepts_a_pick_ninety_seconds_into_hero_selection() {
    // Dota 7.42a, build 6997: All Pick remains in hero selection for 105 seconds.
    let (_, [bot, _]) = TestServer::arena_duel(HeroId::LINA, HeroId::KUNKKA);
    let mut lua = workshop(
        &[bot],
        &[(
            "hero_selection",
            r#"
        function Think()
            assert(GetGameStateTimeRemaining() == 15, 'All Pick time remaining at 90 seconds')
            SelectHero(0, 'npc_dota_hero_lina')
        end
    "#,
        )],
    );
    let server =
        bota_server::local::LocalLobby::new(bota_core::DOTA_ID, RulePreset::Default, 71, false)
            .expect("All Pick lobby");
    let mut lobby = bota_client_core::Lobby::default();
    lobby.observe(&server.state(90_000));
    lua.set_selection_lobby(bota_core::DOTA_ID, RulePreset::Default, &lobby)
        .expect("lobby");
    let turn = lua
        .select_heroes(90 * bota_core::rules::TICKS_PER_SECOND)
        .expect("draft frame");
    assert!(turn.failures.is_empty(), "{:?}", turn.failures);
    assert_eq!(lobby.pick, PickPhase::Late { left_ms: 15_000 });
    assert!(turn.complete);
}

#[test]
fn invalid_incoming_damage_does_not_abort_the_script() {
    // Dota 7.42a, build 6997, accepts these numbers but is wrong to return a negative damage value.
    let (server, [bot, _]) = TestServer::arena_duel(HeroId::LINA, HeroId::KUNKKA);
    let mut lua = workshop(
        &[bot],
        &[(
            "bot_generic",
            r#"
        function Think()
            local bot = GetBot()
            for _, amount in ipairs({0 / 0, -math.huge, math.huge}) do
                assert(bot:GetActualIncomingDamage(amount, DAMAGE_TYPE_PHYSICAL) >= 0)
            end
        end
    "#,
        )],
    );
    think(&mut lua, &server, bot);
}

#[test]
fn neutral_unit_list_contains_neutral_map_objectives() {
    // Dota 7.42a, build 6997: this list includes both pools, XP shrines and Twin Gates.
    let (server, [bot, _]) = TestServer::arena_duel(HeroId::LINA, HeroId::KUNKKA);
    let mut lua = workshop(
        &[bot],
        &[(
            "bot_generic",
            r#"
        function Think()
            local counts = {}
            for _, unit in ipairs(GetUnitList(UNIT_LIST_NEUTRAL_CREEPS)) do
                local name = unit:GetUnitName()
                counts[name] = (counts[name] or 0) + 1
            end
            assert(counts.npc_dota_xp_fountain == 2, 'XP shrines')
            assert(counts.npc_dota_unit_twin_gate == 2, 'Twin Gates')
            assert(counts.npc_dota_lotus_pool == 2, 'Lotus Pools')
        end
    "#,
        )],
    );
    think(&mut lua, &server, bot);
}

#[test]
fn level_one_offensive_power_uses_four_seconds_of_attacks() {
    // Dota 7.42a, build 6997: level-one Lina with 53 damage and a 1.322 second attack interval reads 160.34.
    let (mut server, [bot, _]) = TestServer::arena_duel(HeroId::LINA, HeroId::KUNKKA);
    server.advance(30.s());
    let mut lua = workshop(
        &[bot],
        &[(
            "bot_generic",
            r#"
        function Think()
            local bot = GetBot()
            local expected = 4 * bot:GetAttackDamage() / bot:GetSecondsPerAttack()
            assert(math.abs(bot:GetRawOffensivePower() - expected) < 0.1)
            assert(math.abs(bot:GetOffensivePower() - expected) < 0.1)
        end
    "#,
        )],
    );
    think(&mut lua, &server, bot);
}

#[test]
fn workshop_damage_callback_receives_the_observed_attacker_and_victim() {
    // Dota 7.42a, build 6997: the installed player's callback receives one table per damage event.
    let (mut server, [bot, attacker]) = TestServer::arena([
        Seat::rad(HeroId::KUNKKA).passive(),
        Seat::dire(HeroId::LINA)
            .passive()
            .learn(ability("lina_dragon_slave"), 1),
    ])
    .build();
    let mut lua = workshop(
        &[bot],
        &[(
            "bot_generic",
            r#"
        local installed, hits = false, 0
        function Think()
            local bot = GetBot()
            if installed then
                assert(hits == 1, 'expected exactly one damage signal')
                return
            end
            installed = true
            local enemy = assert(GetUnitList(UNIT_LIST_ENEMY_HEROES)[1])
            InstallDamageCallback(bot:GetPlayerID(), function(event)
                assert(event.player_id == bot:GetPlayerID() and event.unit == bot)
                assert(event.attacking_player_id == enemy:GetPlayerID() and event.attacking_unit == enemy)
                assert(event.damage > 0)
                hits = hits + 1
            end)
        end
    "#,
        )],
    );
    think(&mut lua, &server, bot);
    let target = server.session(bot).own_hero().expect("hero").pos;
    server
        .hero(attacker)
        .cast_on(ability("lina_dragon_slave"), target)
        .until_damage_on(bot);
    think(&mut lua, &server, bot);
}

#[test]
fn dead_courier_triggers_its_workshop_callback_once() {
    // Dota 7.42a, build 6997: courier deaths report the courier's side in a table.
    let (mut server, [bot, _]) = TestServer::fountain_duel(HeroId::LINA, HeroId::KUNKKA);
    let courier = server.courier(bot).expect("courier");
    let mut lua = workshop(
        &[bot],
        &[(
            "bot_generic",
            r#"
        local installed, deaths = false, 0
        function Think()
            if installed then
                assert(deaths == 1, 'expected exactly one courier death signal')
                return
            end
            installed = true
            InstallCourierDeathCallback(function(event)
                assert(event.team == TEAM_RADIANT and event.unit ~= nil)
                deaths = deaths + 1
            end)
        end
    "#,
        )],
    );
    think(&mut lua, &server, bot);
    server.hero(bot).destroy(courier);
    server.wait_death(courier);
    think(&mut lua, &server, bot);
}

#[test]
fn an_unreachable_path_request_completes_with_an_empty_path() {
    // Dota 7.42a, build 6997: an unavailable route calls back with zero distance, its ID and empty waypoints.
    let (mut server, [bot, _]) = TestServer::arena_duel(HeroId::LINA, HeroId::KUNKKA);
    let mut lua = workshop(
        &[bot],
        &[(
            "bot_generic",
            r#"
        local requested, completions = {}, 0
        function Think()
            if next(requested) then
                assert(completions == 2, 'expected one completion per request')
                return
            end
            for _ = 1, 2 do
                local id = GeneratePath(GetBot():GetLocation(), Vector(20000, 20000, 0), {},
                    function(distance, id, path)
                        assert(requested[id] == true and distance == 0 and #path == 0)
                        requested[id] = false
                        completions = completions + 1
                    end)
                requested[id] = true
            end
        end
    "#,
        )],
    );
    think(&mut lua, &server, bot);
    server.hero(bot).stop();
    think(&mut lua, &server, bot);
}

#[test]
fn workshop_cast_callback_receives_the_ability_handle_and_location() {
    // Dota 7.42a, build 6997: a completed non-channelled point cast names its handle and aim.
    let (mut server, [bot, _]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .passive()
            .learn(ability("lina_dragon_slave"), 1),
        Seat::dire(HeroId::KUNKKA).passive(),
    ])
    .build();
    let mut lua = workshop(
        &[bot],
        &[(
            "bot_generic",
            r#"
        local installed, casts = false, 0
        function Think()
            if installed then
                assert(casts == 1, 'expected one cast')
                return
            end
            installed = true
            local bot = GetBot()
            local ability = bot:GetAbilityByName('lina_dragon_slave')
            local aim = bot:GetLocation() + Vector(160, 0, 0)
            InstallCastCallback(bot:GetPlayerID(), function(event)
                assert(event.unit == bot and event.player_id == bot:GetPlayerID())
                assert(event.ability == ability and event.channel_start == false)
                assert(event.location.x == aim.x and event.location.y == aim.y)
                casts = casts + 1
            end)
        end
    "#,
        )],
    );
    think(&mut lua, &server, bot);
    let aim = server.session(bot).own_hero().expect("hero").pos + Vec2::from_ints(160, 0);
    server
        .hero(bot)
        .cast_on(ability("lina_dragon_slave"), aim)
        .until_cast();
    think(&mut lua, &server, bot);
}

#[test]
fn workshop_roshan_death_callback_receives_the_killer() {
    // Dota 7.42a, build 6997: Roshan's callback gives the killer without a courier-style team or unit.
    let (mut server, [bot, _]) = TestServer::arena([
        Seat::rad(HeroId::LINA).passive(),
        Seat::dire(HeroId::KUNKKA).passive(),
    ])
    .with_spectator()
    .build();
    server.start_game();
    let is_roshan = |unit: &bota_proto::UnitView| unit.kind == bota_proto::UnitKind::Roshan;
    let position = server
        .full_view()
        .units()
        .find(|unit| is_roshan(unit))
        .expect("Roshan")
        .pos;
    server.hero(bot).at(position - Vec2::from_ints(350, 0));
    server.wait_until(2.s(), "the bot has vision of Roshan", |server| {
        server.find_unit(bot, is_roshan).is_some()
    });
    let roshan = server.require_unit(bot, is_roshan);
    let mut lua = workshop(
        &[bot],
        &[(
            "bot_generic",
            r#"
        local installed, deaths = false, 0
        function Think()
            if installed then
                assert(deaths == 1, 'expected one Roshan death')
                return
            end
            installed = true
            local bot = GetBot()
            InstallRoshanDeathCallback(function(event)
                assert(event.killer == bot and event.unit == nil and event.team == nil)
                deaths = deaths + 1
            end)
        end
    "#,
        )],
    );
    think(&mut lua, &server, bot);
    server.hero(bot).destroy(roshan);
    server.wait_death(roshan);
    think(&mut lua, &server, bot);
}

#[test]
fn workshop_thinkers_include_the_allied_base_blocker_bodies() {
    // Dota 7.42a, build 6997: the two allied field rows expose thirty thinker handles.
    let (server, [bot, _]) = TestServer::arena_duel(HeroId::LINA, HeroId::KUNKKA);
    let mut lua = workshop(
        &[bot],
        &[(
            "bot_generic",
            r#"
        function Think()
            local thinkers = GetUnitList(UNIT_LIST_THINKERS)
            assert(#thinkers == 30, 'expected both rows of allied base blocker thinkers')
            for _, unit in ipairs(thinkers) do
                assert(not unit:IsNull() and unit:GetTeam() == TEAM_RADIANT)
                assert(unit:GetUnitName() == 'npc_dota_thinker')
            end
            local first = thinkers[1]:GetLocation()
            assert(math.abs(first.x + 7517.60) < 0.1 and math.abs(first.y + 2929.40) < 0.1)
        end
    "#,
        )],
    );
    think(&mut lua, &server, bot);
}
