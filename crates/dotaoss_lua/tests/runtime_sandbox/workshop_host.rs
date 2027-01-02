use dotaoss_lua::{BotSeat, LuaTeam, ModuleBank, SCRIPT_LIMITS, TeamTurn};
use dotaoss_proto::{
    AbilityId, ControlKind, DamageKind, HeroId, ItemId, Order, PickPhase, RulePreset, SlotId,
    StatusFlags, UnitKind, Vec2,
};
use dotaoss_testkit::{DurationExt, Seat, SeatHandle, TestServer, ability, arena_east, item};
use dotaoss_world::LocalLobbyKits as _;

fn workshop(seats: &[SeatHandle], scripts: &[(&str, &str)]) -> LuaTeam {
    let mut modules = ModuleBank::new(SCRIPT_LIMITS);
    modules.prepare_workshop();
    for &(name, source) in scripts {
        modules.insert(name, source.as_bytes()).expect(name);
    }
    let bots: Vec<_> = seats
        .iter()
        .map(|seat| BotSeat {
            slot: SlotId::new(u8::try_from(seat.index()).expect("seat index")).expect("slot"),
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
    let session = dotaoss_bot_sdk::BotSession::new(server.session(viewer).clone());
    let turn = lua.think(&session).expect("think");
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
    .build_with(&dotaoss_world::KITS);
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
    .build_with(&dotaoss_world::KITS);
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
    .build_with(&dotaoss_world::KITS);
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
    .build_with(&dotaoss_world::KITS);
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
fn visible_enemy_castability_and_cooldown_sentinels_are_independent() {
    // Dota 7.42a, build 6997: a visible enemy reports castability while cooldowns stay private.
    let (mut server, [bot, opponent]) = TestServer::arena([
        Seat::rad(HeroId::LINA).passive(),
        Seat::dire(HeroId::KUNKKA)
            .passive()
            .learn(ability("kunkka_torrent"), 1)
            .learn(ability("kunkka_tidebringer"), 1)
            .item(ItemId::BLINK_DAGGER)
            .item(ItemId::MAGIC_WAND),
    ])
    .with_fog()
    .build_with(&dotaoss_world::KITS);
    let mut lua = workshop(
        &[bot],
        &[(
            "bot_generic",
            r#"
        local phase, last_torrent, last_blink = 0
        function Think()
            phase = phase + 1
            if phase == 6 then
                assert(not last_torrent:IsFullyCastable() and not last_blink:IsFullyCastable(), 'fogged handles')
                return
            end
            local enemy = GetUnitList(UNIT_LIST_ENEMY_HEROES)[1]
            local torrent = enemy:GetAbilityByName('kunkka_torrent')
            local blink = enemy:GetItemInSlot(enemy:FindItemSlot('item_blink'))
            local wand = enemy:GetItemInSlot(enemy:FindItemSlot('item_magic_wand'))
            for _, spell in ipairs({assert(torrent), assert(blink), assert(wand)}) do
                assert(spell:GetCooldownTimeRemaining() == -1, spell:GetName())
                assert(spell:IsCooldownReady() == false, spell:GetName())
            end
            assert(torrent:IsFullyCastable() == (phase ~= 2 and phase ~= 4), 'Torrent, phase '..phase)
            assert(blink:IsFullyCastable() == (phase ~= 3 and phase ~= 4), 'Blink, phase '..phase)
            assert(wand:IsFullyCastable(), 'Wand castability ignores its charges')
            assert(enemy:GetAbilityByName('kunkka_tidebringer'):IsFullyCastable(), 'trained Tidebringer')
            assert(not enemy:GetAbilityByName('kunkka_ghostship'):IsFullyCastable(), 'untrained Ghostship')
            last_torrent, last_blink = torrent, blink
        end
    "#,
        )],
    );
    think(&mut lua, &server, bot);
    let target = server.session(bot).own_hero().expect("hero").pos;
    server
        .hero(opponent)
        .cast_on(ability("kunkka_torrent"), target)
        .until_cast();
    think(&mut lua, &server, bot);
    server.hero(opponent).refresh();
    server.hit(bot, opponent, 20, DamageKind::Pure);
    assert!(server.view(opponent).item_cooldown(ItemId::BLINK_DAGGER) >= 2.s());
    think(&mut lua, &server, bot);
    server.set_mana(opponent, 0);
    think(&mut lua, &server, bot);
    server.wait_until(4.s(), "Blink's damage lock ends", |server| {
        server
            .view(opponent)
            .item_cooldown(ItemId::BLINK_DAGGER)
            .is_zero()
    });
    server.hero(opponent).refresh();
    server.hero(bot).control(opponent, ControlKind::Hex, 2.s());
    think(&mut lua, &server, bot);
    server.hero(opponent).at(arena_east(4000));
    assert!(
        server
            .find_unit(bot, |unit| unit.hero == Some(opponent.hero()))
            .is_none()
    );
    think(&mut lua, &server, bot);
}

#[test]
fn a_nonfinite_mode_desire_leaves_other_modes_running() {
    // Dota 7.42a, build 6997: a NaN push desire leaves the laning Think running.
    let (server, [bot, _]) =
        TestServer::arena_duel_with(&dotaoss_world::KITS, HeroId::HUSKAR, HeroId::KUNKKA);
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
            .any(|order| matches!(order.unit_order().cloned(), Some(Order::Move { .. })))
    );
}

#[test]
fn a_takeover_think_suppresses_modes_and_ability_item_usage_but_keeps_item_purchase() {
    // Dota 7.42a, build 6997: a hero takeover and its item purchase script run together.
    let (mut server, [bot, _]) =
        TestServer::fountain_duel_with(&dotaoss_world::KITS, HeroId::TINY, HeroId::KUNKKA);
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
            .any(|order| matches!(order.unit_order().cloned(), Some(Order::Move { .. })))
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
    let (server, [bot, _]) =
        TestServer::arena_duel_with(&dotaoss_world::KITS, HeroId::LINA, HeroId::KUNKKA);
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
    .build_with(&dotaoss_world::KITS);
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
    let (mut server, [bot, _]) =
        TestServer::fountain_duel_with(&dotaoss_world::KITS, HeroId::LINA, HeroId::KUNKKA);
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
    let (server, [bot, _]) =
        TestServer::fountain_duel_with(&dotaoss_world::KITS, HeroId::LINA, HeroId::KUNKKA);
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
    .build_with(&dotaoss_world::KITS);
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
    .build_with(&dotaoss_world::KITS);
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
    .build_with(&dotaoss_world::KITS);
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
fn legacy_courier_purchase_for_another_seat_returns_68_without_an_order() {
    // Dota 7.42a, build 6997: a foreign courier refuses the purchase with code 68.
    let (mut server, [first, bot, _]) = TestServer::builder()
        .arena_defaults()
        .seats([
            Seat::rad(HeroId::TINY),
            Seat::rad(HeroId::LINA),
            Seat::dire(HeroId::KUNKKA),
        ])
        .build_with(&dotaoss_world::KITS);
    let mut lua = workshop(
        &[bot],
        &[(
            "bot_generic",
            r#"
        function Think()
            local courier = GetCourier(0)
            assert(courier ~= GetCourierForPlayer(GetBot():GetPlayerID()))
            assert(courier:ActionImmediate_PurchaseItem('item_branches') == 68, 'foreign courier result')
        end
    "#,
        )],
    );
    let turn = think(&mut lua, &server, bot);
    assert!(turn.bots[0].orders.is_empty());
    let gold = server.player(bot).gold();
    let teammate_gold = server.player(first).gold();
    server.step_issued(bot, &turn.bots[0].orders);
    assert_eq!(server.player(bot).gold(), gold);
    assert_eq!(server.player(first).gold(), teammate_gold);
}

#[test]
fn a_full_courier_delivers_its_cargo_when_the_stash_has_another_item() {
    let (mut server, [bot, _]) = TestServer::arena([
        Seat::rad(HeroId::LINA).gold(2000).passive(),
        Seat::dire(HeroId::KUNKKA).passive(),
    ])
    .build_with(&dotaoss_world::KITS);
    let courier = server.courier(bot).expect("courier");
    let capacity = server.actor_view(courier).as_view().items.len();
    let stash_capacity = server
        .session(bot)
        .own_player()
        .expect("player")
        .stash()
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
            .stash()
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
            .stash()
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
    let (server, [bot, _]) =
        TestServer::arena_duel_with(&dotaoss_world::KITS, HeroId::LINA, HeroId::KUNKKA);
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
    .build_with(&dotaoss_world::KITS);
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
fn workshop_debug_pause_pauses_the_match_and_returns_no_values() {
    // Dota 7.42a, build 6997: DebugPause pauses the game even with sv_cheats off.
    let (mut server, [bot, _]) = TestServer::builder()
        .cheats(false)
        .seats([Seat::rad(HeroId::LINA), Seat::dire(HeroId::KUNKKA)])
        .build_with(&dotaoss_world::KITS);
    let mut lua = workshop(
        &[bot],
        &[(
            "bot_generic",
            r#"
        function Think()
            assert(select('#', DebugPause()) == 0, 'unexpected return value')
        end
    "#,
        )],
    );
    let turn = think(&mut lua, &server, bot);
    assert_eq!(
        turn.bots[0].actions,
        [dotaoss_proto::MatchAction::DebugPause]
    );
    for &action in &turn.bots[0].actions {
        server.match_action(bot, action);
    }
    server.step_issued(bot, &turn.bots[0].orders);
    assert_eq!(
        server.session(bot).pause().unwrap().paused_by,
        Some(SlotId::of::<0>())
    );
    let paused_at = server.game_time();
    server.advance(1.s());
    assert_eq!(server.game_time(), paused_at);
}

#[test]
fn all_pick_accepts_a_pick_ninety_seconds_into_hero_selection() {
    // Dota 7.42a, build 6997: All Pick remains in hero selection for 105 seconds.
    let (_, [bot, _]) =
        TestServer::arena_duel_with(&dotaoss_world::KITS, HeroId::LINA, HeroId::KUNKKA);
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
    let mut server = dotaoss_world::local::LocalLobby::new(
        dotaoss_core::DOTA_ID,
        RulePreset::Default,
        71,
        false,
    )
    .expect("All Pick lobby");
    let mut lobby = dotaoss_client_sdk::Lobby::default();
    lobby.observe(&server.state(90_000));
    lua.set_selection_lobby(dotaoss_core::DOTA_ID, RulePreset::Default, &lobby)
        .expect("lobby");
    let turn = lua
        .select_heroes(90 * dotaoss_core::rules::TICKS_PER_SECOND)
        .expect("draft frame");
    assert!(turn.failures.is_empty(), "{:?}", turn.failures);
    assert_eq!(
        lobby.pick,
        PickPhase::Late {
            left: dotaoss_proto::GameSpan::from_millis(15_000)
        }
    );
    assert!(turn.complete);
}

#[test]
fn invalid_incoming_damage_does_not_abort_the_script() {
    // Dota 7.42a, build 6997, accepts these numbers but is wrong to return a negative damage value.
    let (server, [bot, _]) =
        TestServer::arena_duel_with(&dotaoss_world::KITS, HeroId::LINA, HeroId::KUNKKA);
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
    let (server, [bot, _]) =
        TestServer::arena_duel_with(&dotaoss_world::KITS, HeroId::LINA, HeroId::KUNKKA);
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
    let (mut server, [bot, _]) =
        TestServer::arena_duel_with(&dotaoss_world::KITS, HeroId::LINA, HeroId::KUNKKA);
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
    .build_with(&dotaoss_world::KITS);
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
fn workshop_callbacks_name_summon_and_illusion_attackers_for_hero_damage() {
    // Dota 7.42a routes damage to the victim hero's player, including a hero illusion's owner.
    // An owned non-hero can also be the attacker, but taking damage doesn't call its owner.
    let (mut server, [lina, chen]) = TestServer::arena([
        Seat::rad(HeroId::LINA).held(),
        Seat::dire(HeroId::CHEN)
            .level(7)
            .learn(AbilityId::HOLY_PERSUASION, 4)
            .item(ItemId::MANTA)
            .held(),
    ])
    .build_with(&dotaoss_world::KITS);
    let at = server.view(lina).pos + Vec2::from_ints(0, 100);
    let centaur = server.spawn_demo_neutral_at(chen, dotaoss_core::NeutralKind::CentaurKhan, at);
    server
        .hero(chen)
        .cast_on(AbilityId::HOLY_PERSUASION, centaur)
        .until_cast();
    server.unit(centaur).stop();
    server.hero(chen).use_item(ItemId::MANTA).until_cast();
    server.wait_status_end(chen, StatusFlags::INVULNERABLE);
    let images = server.illusions_of(chen);
    assert!(!images.is_empty(), "Manta must spawn Chen illusions");
    for &unit in &images {
        server.unit(unit).hold();
    }
    let image = images[0];
    // A forced VScript cast from a normal illusion works in Dota 7.42a. Dota is wrong to allow
    // that cast. An ordinary illusion in DotaOSS cannot cast its copied spells.
    server
        .unit(image)
        .try_cast_on(AbilityId::HOLY_PERSUASION, centaur)
        .expect_any_rejected();

    let script = [(
        "bot_generic",
        r#"
        local registered, summon_hits, illusion_hits, illusion_hurt = false, 0, 0, 0
        function Think()
            if registered then
                assert(summon_hits >= 1 and illusion_hits == 1 and illusion_hurt == 1, 'callback counts')
                return
            end
            registered = true
            local bot = GetBot()
            local enemy = assert(GetUnitList(UNIT_LIST_ENEMY_HEROES)[1])
            local lina, chen = bot, enemy
            if GetTeam() == TEAM_DIRE then lina, chen = enemy, bot end
            InstallCastCallback(chen:GetPlayerID(), function()
                error('a controlled Centaur does not deliver a cast callback')
            end)
            InstallDamageCallback(chen:GetPlayerID(), function(event)
                assert((GetTeam() ~= TEAM_DIRE or event.unit ~= chen) and event.unit:GetUnitName() == 'npc_dota_hero_chen', 'unexpected damage to a summon')
                assert(event.unit:IsIllusion() == (GetTeam() == TEAM_DIRE) and event.attacking_unit == lina)
                illusion_hurt = illusion_hurt + 1
            end)
            InstallDamageCallback(lina:GetPlayerID(), function(event)
                assert(event.unit == lina and event.player_id == lina:GetPlayerID())
                if GetTeam() == TEAM_RADIANT and event.attacking_unit == nil then
                    assert(event.attacking_player_id == -1 and event.ability == nil)
                    illusion_hits = illusion_hits + 1
                    return
                end
                assert(event.attacking_player_id == chen:GetPlayerID())
                local attacker = assert(event.attacking_unit)
                if attacker:GetUnitName() == 'npc_dota_neutral_centaur_khan' then
                    assert(event.ability:GetName() == 'centaur_khan_war_stomp')
                    summon_hits = summon_hits + 1
                else
                    assert(GetTeam() == TEAM_DIRE and attacker ~= chen and attacker:GetUnitName() == 'npc_dota_hero_chen')
                    assert(event.ability == nil and attacker:IsIllusion())
                    illusion_hits = illusion_hits + 1
                end
            end)
        end
    "#,
    )];
    let mut radiant = workshop(&[lina], &script);
    let mut dire = workshop(&[chen], &script);
    think(&mut radiant, &server, lina);
    think(&mut dire, &server, chen);
    server.hit(lina, centaur, 31, DamageKind::Pure);
    server.hit(lina, image, 41, DamageKind::Pure);
    server.unit(image).hit(lina, 17, DamageKind::Pure);
    server
        .unit(centaur)
        .cast(ability("centaur_khan_war_stomp"))
        .until_damage_on(lina);
    think(&mut radiant, &server, lina);
    think(&mut dire, &server, chen);
}

#[test]
fn workshop_cast_callback_names_a_cast_capable_illusion() {
    let (mut server, [bot, venge]) = TestServer::arena([
        Seat::rad(HeroId::LINA).passive(),
        Seat::dire(HeroId::VENGEFUL_SPIRIT)
            .level(12)
            .learn(AbilityId::MAGIC_MISSILE, 4)
            .learn(AbilityId::VENGEANCE_AURA, 4)
            .scepter()
            .passive(),
    ])
    .build_with(&dotaoss_world::KITS);
    let mut lua = workshop(
        &[bot],
        &[(
            "bot_generic",
            r#"
        local registered, casts = false, 0
        function Think()
            if registered then
                assert(casts == 1, 'expected one cast from the Scepter illusion')
                return
            end
            registered = true
            local hero = assert(GetUnitList(UNIT_LIST_ENEMY_HEROES)[1])
            local player = hero:GetPlayerID()
            InstallCastCallback(player, function(event)
                assert(event.player_id == player and event.unit ~= hero)
                assert(event.ability:GetName() == 'vengefulspirit_magic_missile')
                casts = casts + 1
            end)
        end
    "#,
        )],
    );
    think(&mut lua, &server, bot);
    server.kill_credited(bot, venge);
    let illusion = server.wait_spawn(venge, "Scepter illusion", |unit| {
        unit.is_illusion
            && unit
                .effects
                .iter()
                .any(|effect| effect.id == dotaoss_proto::EffectId::VENGEANCE_HYBRID)
    });
    server
        .unit(illusion)
        .cast_on(AbilityId::MAGIC_MISSILE, bot)
        .until_cast();
    think(&mut lua, &server, bot);
}

#[test]
fn dead_courier_triggers_its_workshop_callback_once() {
    // Dota 7.42a, build 6997: courier deaths report the courier's side in a table.
    let (mut server, [bot, _]) =
        TestServer::fountain_duel_with(&dotaoss_world::KITS, HeroId::LINA, HeroId::KUNKKA);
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
    let (mut server, [bot, _]) =
        TestServer::arena_duel_with(&dotaoss_world::KITS, HeroId::LINA, HeroId::KUNKKA);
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
    .build_with(&dotaoss_world::KITS);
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
    .build_with(&dotaoss_world::KITS);
    server.start_game();
    let is_roshan = |unit: &dotaoss_proto::UnitView| unit.kind == dotaoss_proto::UnitKind::Roshan;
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
fn workshop_roshan_callback_keeps_the_visible_killer_when_roshan_is_in_fog() {
    // Dota 7.42a, build 6997: visibility of Roshan does not gate his death callback.
    assert_roshan_callback_in_fog(false);
}

#[test]
fn workshop_roshan_callback_keeps_a_fogged_enemy_killer_private() {
    // Dota 7.42a is wrong to expose the enemy killer's live handle through this callback
    // when the observing side has no vision of that unit.
    assert_roshan_callback_in_fog(true);
}

fn assert_roshan_callback_in_fog(hide_killer: bool) {
    let (mut server, [bot, killer, spotter]) = TestServer::arena([
        Seat::rad(HeroId::LINA).passive(),
        Seat::dire(HeroId::KUNKKA).passive(),
        Seat::dire(HeroId::AXE).passive(),
    ])
    .with_fog()
    .with_spectator()
    .build_with(&dotaoss_world::KITS);
    server.start_game();
    let pit = server
        .full_view()
        .units()
        .find(|unit| unit.kind == UnitKind::Roshan)
        .unwrap()
        .pos;
    assert!(server.roshan(bot).is_none() && server.roshan(killer).is_none());
    server.hero(spotter).at(pit - Vec2::from_ints(350, 0));
    server.wait_until(2.s(), "Dire has vision of Roshan", |server| {
        server.roshan(killer).is_some()
    });
    let roshan = server.roshan(killer).expect("Dire sees Roshan");
    assert!(
        server.roshan(bot).is_none(),
        "Radiant has no vision of Roshan"
    );
    if hide_killer {
        server.hero(killer).at(arena_east(4000));
    }
    assert_eq!(server.entity_of(bot, killer).is_some(), !hide_killer);
    let script = [(
        "bot_generic",
        r#"
        local registered, deaths = false, 0
        function Think()
            if registered then
                assert(deaths == 1, 'expected one Roshan callback')
                return
            end
            registered = true
            local killer
            if GetTeam() == TEAM_DIRE then
                killer = GetBot()
            else
                for _, enemy in ipairs(GetUnitList(UNIT_LIST_ENEMY_HEROES)) do
                    if enemy:GetUnitName() == 'npc_dota_hero_kunkka' then killer = enemy; break end
                end
            end
            InstallRoshanDeathCallback(function(event)
                assert(event.killer == killer and event.unit == nil and event.team == nil, 'Roshan killer')
                deaths = deaths + 1
            end)
        end
    "#,
    )];
    let mut radiant = workshop(&[bot], &script);
    let mut dire = workshop(&[killer], &script);
    think(&mut radiant, &server, bot);
    think(&mut dire, &server, killer);
    server.hero(killer).destroy(roshan);
    server.wait_death(roshan);
    think(&mut radiant, &server, bot);
    think(&mut dire, &server, killer);
}

#[test]
fn workshop_thinkers_include_the_allied_base_blocker_bodies() {
    // Dota 7.42a, build 6997: the two allied field rows expose thirty thinker handles.
    let (server, [bot, _]) =
        TestServer::arena_duel_with(&dotaoss_world::KITS, HeroId::LINA, HeroId::KUNKKA);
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

/// Enigma's three Eidolons and Observer Ward, a Plague Ward and two wolves of his allies, and an
/// enemy's ten Serpent Wards, all in his sight.
fn summons_and_wards() -> (TestServer, SeatHandle) {
    let (mut server, [enigma, venomancer, lycan, shaman]) = TestServer::arena([
        Seat::rad(HeroId::ENIGMA)
            .level(7)
            .learn(AbilityId::DEMONIC_CONVERSION, 1)
            .item(ItemId::OBSERVER_WARD)
            .passive(),
        Seat::rad(HeroId::VENOMANCER)
            .offset(0, 300)
            .level(7)
            .learn(AbilityId::PLAGUE_WARD, 1)
            .passive(),
        Seat::rad(HeroId::LYCAN)
            .offset(0, -300)
            .level(7)
            .learn(AbilityId::SUMMON_WOLVES, 1)
            .passive(),
        Seat::dire(HeroId::SHADOW_SHAMAN)
            .east(500)
            .level(7)
            .learn(AbilityId::MASS_SERPENT_WARD, 1)
            .passive(),
    ])
    .build_with(&dotaoss_world::KITS);
    server
        .hero(enigma)
        .cast_on(AbilityId::DEMONIC_CONVERSION, arena_east(150))
        .until_cast();
    server
        .hero(enigma)
        .use_item_on(ItemId::OBSERVER_WARD, arena_east(100))
        .until_cast();
    server
        .hero(venomancer)
        .cast_on(AbilityId::PLAGUE_WARD, arena_east(200))
        .until_cast();
    server
        .hero(lycan)
        .cast(AbilityId::SUMMON_WOLVES)
        .until_cast();
    server
        .hero(shaman)
        .cast_on(AbilityId::MASS_SERPENT_WARD, arena_east(400))
        .until_cast();
    server.advance(100.ms());
    (server, enigma)
}

#[test]
fn attack_projectile_speed_is_a_number_for_every_summon_and_ward() {
    // The `ProjectileSpeed` of each unit's script, and 0 for one that throws nothing: packs do
    // arithmetic on the answer for every creep-like unit around, so it is never nil.
    let (server, enigma) = summons_and_wards();
    let mut lua = workshop(
        &[enigma],
        &[(
            "bot_generic",
            r#"
        local function speeds(...)
            local found = {}
            for _, list in ipairs({ ... }) do
                for _, unit in pairs(GetUnitList(list)) do
                    local speed = unit:GetAttackProjectileSpeed()
                    assert(type(speed) == 'number', 'list ' .. list .. ' holds a ' .. type(speed))
                    found[speed] = (found[speed] or 0) + 1
                end
            end
            return found
        end
        function Think()
            speeds(UNIT_LIST_ALL)
            local summons = speeds(UNIT_LIST_ALLIED_CREEPS, UNIT_LIST_ALLIED_OTHER)
            assert(summons[900] == 3, 'three Eidolons throw at 900')
            assert(summons[0] >= 2, 'two wolves throw nothing')
            local wards = speeds(UNIT_LIST_ALLIED_WARDS)
            assert(wards[1900] == 1, 'a Plague Ward throws at 1900')
            assert(wards[0] == 1, 'an Observer Ward throws nothing')
            local serpents = speeds(UNIT_LIST_ENEMY_WARDS)
            assert(serpents[900] == 10 and next(serpents, 900) == nil, 'ten Serpent Wards at 900')
        end
    "#,
        )],
    );
    think(&mut lua, &server, enigma);
}

#[test]
fn hero_illusions_seat_their_abilities_in_the_slots_of_the_hero_script() {
    // Dota's `Ability6` of Vengeful Spirit is Nether Swap, after an empty fifth slot, on the hero
    // and on the replica Dark Seer's wall makes of it alike.
    let (mut server, [seer, venge]) = TestServer::arena([
        Seat::rad(HeroId::DARK_SEER)
            .level(12)
            .learn(AbilityId::WALL_OF_REPLICA, 1)
            .passive(),
        Seat::dire(HeroId::VENGEFUL_SPIRIT)
            .level(12)
            .east(250)
            .learn(AbilityId::NETHER_SWAP, 1)
            .passive(),
    ])
    .build_with(&dotaoss_world::KITS);
    let start = arena_east(250);
    server
        .hero(seer)
        .cast_vector(
            AbilityId::WALL_OF_REPLICA,
            start,
            start + Vec2::from_ints(0, 250),
        )
        .until_cast();
    server.advance(300.ms());
    assert_eq!(server.illusions_of(seer).len(), 1, "one replica: {venge:?}");
    let mut lua = workshop(
        &[seer],
        &[(
            "bot_generic",
            r#"
        local minions = 0
        local function named(unit, slot)
            local ability = unit:GetAbilityInSlot(slot)
            return ability and ability:GetName()
        end
        function MinionThink(minion)
            minions = minions + 1
            assert(minion:IsIllusion() and minion:GetUnitName() == 'npc_dota_hero_vengefulspirit')
            local enemy = assert(GetUnitList(UNIT_LIST_ENEMY_HEROES)[1])
            for slot = 0, 5 do
                assert(named(minion, slot) == named(enemy, slot),
                    slot .. ' holds ' .. tostring(named(minion, slot)))
            end
            assert(named(minion, 4) == nil, 'the fifth slot is empty')
            assert(named(minion, 5) == 'vengefulspirit_nether_swap')
            assert(minion:GetAbilityInSlot(5):GetLevel() == 1)
            minion:Action_MoveToLocation(Vector(1, 2, 0))
        end
        function Think()
            local slotted = 0
            for _, unit in pairs(GetUnitList(UNIT_LIST_ALLIES)) do
                if unit:IsIllusion() and named(unit, 5) == 'vengefulspirit_nether_swap' then
                    slotted = slotted + 1
                end
            end
            assert(slotted == 1, 'the replica is in the list of allies')
        end
    "#,
        )],
    );
    let turn = think(&mut lua, &server, seer);
    let moved = turn.bots[0].orders.iter().any(|order| {
        order.unit_order()
            == Some(&Order::Move {
                target: dotaoss_proto::NavTarget::Pos(Vec2::from_ints(9217, 9218)),
            })
    });
    assert!(moved, "MinionThink ran to its end: {:?}", turn.bots[0]);
}

#[test]
fn enemy_illusions_seat_their_abilities_like_their_hero_and_keep_its_secrets() {
    // An enemy's illusions read as the hero they copy: Nether Swap in the sixth slot, its rank
    // unknown until it is seen cast, its cooldown behind Dota's sentinels.
    let (mut server, [lina, venge]) = TestServer::arena([
        Seat::rad(HeroId::LINA).passive(),
        Seat::dire(HeroId::VENGEFUL_SPIRIT)
            .level(12)
            .east(400)
            .learn(AbilityId::NETHER_SWAP, 1)
            .item(ItemId::MANTA)
            .passive(),
    ])
    .with_fog()
    .build_with(&dotaoss_world::KITS);
    server.hero(venge).use_item(ItemId::MANTA).until_cast();
    server.wait_status_end(venge, StatusFlags::INVULNERABLE);
    assert_eq!(server.illusions_of(venge).len(), 2);
    let mut lua = workshop(
        &[lina],
        &[(
            "bot_generic",
            r#"
        function Think()
            local enemies = GetUnitList(UNIT_LIST_ENEMY_HEROES)
            assert(#enemies == 3, 'the hero and two illusions, not ' .. #enemies)
            for _, enemy in ipairs(enemies) do
                assert(enemy:GetAbilityInSlot(4) == nil, 'the fifth slot is empty')
                local swap = assert(enemy:GetAbilityInSlot(5), 'the sixth slot')
                assert(swap:GetName() == 'vengefulspirit_nether_swap', swap:GetName())
                assert(swap:GetLevel() == nil, 'an unseen rank')
                assert(swap:GetCooldownTimeRemaining() == -1, 'an unseen cooldown')
                assert(swap:IsCooldownReady() == false, 'an unseen cooldown')
            end
            GetBot():Action_MoveToLocation(Vector(1, 2, 0))
        end
    "#,
        )],
    );
    let turn = think(&mut lua, &server, lina);
    assert_eq!(turn.bots[0].orders.len(), 1, "Think ran to its end");
}
