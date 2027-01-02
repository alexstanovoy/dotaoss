//! Lua host tests exercising `LuaTeam` over in-process gym matches.

#![expect(clippy::unwrap_used, reason = "integration test helpers")]

use dotaoss_bot_sdk::{Bot, BotError, BotRng, Commands, Turn};
use dotaoss_client_sdk::IssuedOrder;
use dotaoss_gym::{MatchOutcome, MatchSpec, Player, Privileged, Seated, play_match};
use dotaoss_lua::{BotSeat, Keys, Limits, LuaTeam, ModuleBank, SCRIPT_LIMITS, ScriptKind};
use dotaoss_proto::{
    Cheat, HeroId, ItemId, ItemSlot, MatchAction, Order, Pick, RejectReason, SlotId, Target, Team,
};

struct IdleProbe([SlotId; 1]);

impl Bot for IdleProbe {
    fn seats(&self) -> &[SlotId] {
        &self.0
    }

    fn think(&mut self, turn: Turn<'_>, out: &mut Commands) -> Result<(), BotError> {
        let _ = turn.validate(&self.0, out)?;
        Ok(())
    }
}

fn solo_mid_spec() -> MatchSpec {
    let picks = [Team::Radiant, Team::Dire]
        .into_iter()
        .enumerate()
        .map(|(slot, team)| Pick {
            slot: SlotId::new(slot as u8).expect("slot"),
            hero: HeroId::SHADOW_FIEND,
            team,
        })
        .collect();
    MatchSpec::solo_mid(picks, 123, 12)
}

fn workshop_pack(script: &[u8]) -> ModuleBank {
    let mut modules = ModuleBank::new(SCRIPT_LIMITS);
    modules.prepare_workshop();
    modules.insert("bot_generic", script).unwrap();
    modules
}

fn team_seats(team: Team, hero: HeroId) -> Vec<BotSeat> {
    let start = if team == Team::Radiant { 0u8 } else { 5u8 };
    (start..start + 5)
        .map(|slot| BotSeat {
            slot: SlotId::new(slot).expect("slot"),
            hero,
        })
        .collect()
}

/// Runs a 5v5 match with two workshop packs for `ticks` and returns `(radiant_failures, dire_failures)`.
fn conformance_failures(radiant_bank: ModuleBank, dire_bank: ModuleBank, ticks: u32) -> (u64, u64) {
    let picks: Vec<Pick> = (0u8..10)
        .map(|slot| Pick {
            slot: SlotId::new(slot).expect("slot"),
            team: if slot < 5 { Team::Radiant } else { Team::Dire },
            hero: HeroId::SHADOW_FIEND,
        })
        .collect();
    let spec = MatchSpec::new(dotaoss_core::DOTA_ID, picks, 1, ticks);
    let mut game = Seated::<Privileged>::new(&spec).expect("seated");
    let build = |team, bank| {
        let seats = team_seats(team, HeroId::SHADOW_FIEND);
        let mut lua = LuaTeam::new_with_isolated_initialization(
            team,
            &seats,
            SCRIPT_LIMITS,
            dotaoss_lua::MAX_INITIALIZATION_FUEL,
            Keys {
                hash: [17, 19],
                random: 1,
            },
        )
        .expect("lua team");
        lua.set_modules(bank).expect("modules");
        lua.load_pack().expect("load pack");
        Box::new(lua)
    };
    let teams = [
        build(Team::Radiant, radiant_bank),
        build(Team::Dire, dire_bank),
    ];
    let mut failures = [0u64; 2];
    game.play_teams(teams, false, |teams| {
        for (slot, team) in failures.iter_mut().zip(teams) {
            *slot += team.last_turn().failure_count();
        }
    })
    .expect("play_teams");
    (failures[0], failures[1])
}

#[test]
fn second_seat_item_refusal_releases_team_lua_bot_in_one_tick() {
    let picks = vec![
        Pick {
            slot: SlotId::of::<0>(),
            team: Team::Radiant,
            hero: HeroId::SHADOW_FIEND,
        },
        Pick {
            slot: SlotId::of::<1>(),
            team: Team::Radiant,
            hero: HeroId::LINA,
        },
        Pick {
            slot: SlotId::of::<5>(),
            team: Team::Dire,
            hero: HeroId::SHADOW_FIEND,
        },
    ];
    let mut spec = MatchSpec::solo_mid(picks, 88, 500);
    spec.cheats = true;
    let mut game = Seated::<Player>::new(&spec).expect("seated");

    game.issue(SlotId::of::<1>(), IssuedOrder::cheat(Cheat::StartGame))
        .expect("start");
    game.issue(
        SlotId::of::<1>(),
        IssuedOrder::cheat(Cheat::Item {
            item: ItemId::PHASE_BOOTS,
        }),
    )
    .expect("boots");
    game.step().expect("step 1");
    game.step().expect("step 2");
    game.issue(
        SlotId::of::<1>(),
        IssuedOrder::hero(Order::Use {
            slot: ItemSlot::of::<0>(),
            target: Target::None,
        }),
    )
    .expect("put boots on cooldown");
    game.step().expect("step 3");
    game.step().expect("step 4");

    // Seat 1 tries to use boots while on cooldown on its first Think, then checks whether
    // GetCurrentActionType() returned to IDLE on subsequent ticks (reporting ticks via chat).
    let script = br#"
        local tried = false
        local reported = false
        local elapsed = 0
        function Think()
            local me = GetBot()
            if not tried then
                tried = true
                local boots = me:GetItemInSlot(0)
                assert(boots ~= nil, "expected boots in slot 0")
                me:Action_UseAbility(boots)
                return
            end
            elapsed = elapsed + 1
            if not reported and me:GetCurrentActionType() == BOT_ACTION_TYPE_IDLE then
                reported = true
                me:ActionImmediate_Chat(tostring(elapsed), false)
            end
        end
    "#;
    let seats = [
        BotSeat {
            slot: SlotId::of::<0>(),
            hero: HeroId::SHADOW_FIEND,
        },
        BotSeat {
            slot: SlotId::of::<1>(),
            hero: HeroId::LINA,
        },
    ];
    let mut radiant = LuaTeam::new(
        Team::Radiant,
        &seats,
        Limits::DEFAULT,
        Keys {
            hash: [1, 2],
            random: 3,
        },
    )
    .expect("lua team");
    radiant
        .add_script(SlotId::of::<1>(), ScriptKind::Takeover, "=seat1", script)
        .expect("script");
    let mut dire = IdleProbe([SlotId::of::<5>()]);

    let mut released_after = None;
    for _ in 0..20 {
        game.step_with(&mut [&mut radiant, &mut dire])
            .expect("step_with");
        assert_eq!(
            radiant.last_turn().failure_count(),
            0,
            "lua failure: {:?}",
            radiant.last_turn().failures
        );
        for line in &radiant.last_turn().bots[1].chat {
            if let dotaoss_proto::Body::Text(text) = &line.body {
                released_after = text.parse::<i32>().ok();
            }
        }
        if released_after.is_some() {
            break;
        }
    }
    assert_eq!(
        released_after,
        Some(1),
        "second seat's refused item use must release BotActions in 1 tick, got {released_after:?}"
    );

    // Non-item refused orders (e.g. buying an unaffordable item) must also appear in refusals() with order & reason.
    let expensive = IssuedOrder::hero(Order::Buy {
        item: ItemId::BLINK_DAGGER,
    });
    game.issue(SlotId::of::<0>(), expensive.clone())
        .expect("issue buy");
    game.step().expect("step after buy");
    let buy_refusal = game
        .refusals()
        .into_iter()
        .find(|r| r.slot == SlotId::of::<0>() && r.order == expensive)
        .expect("non-item buy refusal must be retained");
    assert_eq!(buy_refusal.reason, RejectReason::NotEnoughGold);
    assert!(buy_refusal.sequence.is_some());
}

#[test]
fn workshop_lua_debug_pause_stops_play_match() {
    let mut bank = ModuleBank::new(SCRIPT_LIMITS);
    bank.prepare_workshop();
    bank.insert(
        "bot_generic",
        b"local n = 0 function Think() n = n + 1 if n == 3 then DebugPause() end end",
    )
    .expect("insert");
    let mut lua = LuaTeam::new(
        Team::Radiant,
        &[BotSeat {
            slot: SlotId::of::<0>(),
            hero: HeroId::SHADOW_FIEND,
        }],
        SCRIPT_LIMITS,
        Keys {
            hash: [1, 2],
            random: 3,
        },
    )
    .expect("lua");
    lua.set_modules(bank).expect("workshop modules");
    lua.load_pack().expect("pack");
    let mut dire = IdleProbe([SlotId::of::<1>()]);
    let lua_stopped = play_match(&solo_mid_spec(), &mut [&mut lua, &mut dire]).expect("lua stop");
    assert_eq!(lua_stopped.outcome, MatchOutcome::Stopped);
    assert_eq!(lua_stopped.ticks, 3);
    assert_eq!(lua_stopped.stats.duration.count(), lua_stopped.ticks);
    assert_eq!(lua_stopped.stats.slots.len(), 2);
    assert!(
        lua_stopped
            .stats
            .slots
            .iter()
            .all(|slot| slot.current_net_worth > 0)
    );
    let _ = MatchAction::DebugPause;
}

#[test]
fn lua_team_bot_trait_continues_past_skipped_tick_and_rejects_repeated_tick() {
    let mut game = Seated::<Player>::new(&solo_mid_spec()).expect("seated");
    let seats = [SlotId::of::<0>()];
    let mut lua = LuaTeam::new(
        Team::Radiant,
        &[BotSeat {
            slot: SlotId::of::<0>(),
            hero: HeroId::SHADOW_FIEND,
        }],
        Limits::DEFAULT,
        Keys {
            hash: [1, 2],
            random: 3,
        },
    )
    .expect("lua");
    let mut rng = BotRng::new(1);
    let mut commands = Commands::for_seats(&seats).expect("commands");

    let s0 = game.session(SlotId::of::<0>()).expect("s0");
    let tick1 = s0.tick().expect("tick 1");
    Bot::think(
        &mut lua,
        Turn {
            tick: tick1,
            sessions: &[s0],
            rng: &mut rng,
        },
        &mut commands,
    )
    .expect("tick 1");

    // Advance two ticks without invoking lua (simulating a skipped tick).
    game.step().expect("step 1");
    game.step().expect("step 2");
    commands.clear();
    let s0 = game.session(SlotId::of::<0>()).expect("s0");
    let tick3 = s0.tick().expect("tick 3");
    assert_eq!(tick3.index(), tick1.index() + 2);
    Bot::think(
        &mut lua,
        Turn {
            tick: tick3,
            sessions: &[s0],
            rng: &mut rng,
        },
        &mut commands,
    )
    .expect("LuaTeam Bot::think must accept a skipped tick");

    // Repeating tick 3 must still be refused.
    commands.clear();
    assert!(
        Bot::think(
            &mut lua,
            Turn {
                tick: tick3,
                sessions: &[s0],
                rng: &mut rng,
            },
            &mut commands,
        )
        .is_err(),
        "LuaTeam Bot::think must reject a repeated tick"
    );
}

#[cfg(feature = "native")]
#[test]
fn lua_scripts_read_hero_animation_activity() {
    // An idle or running hero reports its animation activity (1500 idle, 1502 run); -1 means no animation data loaded.
    let reads = workshop_pack(
        b"
        local frame = 0
        function Think()
            frame = frame + 1
            local bot = GetBot()
            assert(bot:GetAnimActivity() == (frame == 1 and 1500 or 1502), 'wrong animation activity')
            assert(bot:GetAnimCycle() >= 0 and bot:GetAnimCycle() <= 1, 'invalid animation cycle')
            if frame == 1 then bot:Action_MoveToLocation(Vector(0, 0, 0)) end
        end
    ",
    );
    let mut modules = [reads, workshop_pack(b"function Think() end")];
    dotaoss_lua::native::prepare_activity_profiles(&mut modules).expect("activity profiles");
    let [radiant, dire] = modules;
    let (rad_failures, _) = conformance_failures(radiant, dire, 12);
    assert_eq!(rad_failures, 0);
}

#[test]
fn town_portal_of_every_seat_channels_and_teleports_the_hero() {
    // A lone Action_UseAbilityOnLocation of the opening Town Portal Scroll at the seat's tier-1 mid tower channels
    // and puts the hero beside the tower, whichever seat of the team casts it.
    let script = b"
        local frame, cast, start = 0, nil, nil
        function Think()
            frame = frame + 1
            local bot = GetBot()
            local tower = GetTower(GetTeam(), TOWER_MID_1)
            if cast == nil and DotaTime() >= 10 then
                cast = frame
                start = bot:GetLocation()
                bot:Action_UseAbilityOnLocation(bot:GetItemInSlot(15), tower:GetLocation())
            elseif cast and frame == cast + 10 then
                assert(bot:IsChanneling(), 'seat ' .. bot:GetPlayerID() .. ' stopped channelling its Town Portal')
            elseif cast and frame == cast + 300 then
                assert(GetUnitToUnitDistance(bot, tower) < 600, 'seat ' .. bot:GetPlayerID() .. ' never arrived: ' .. GetUnitToUnitDistance(bot, tower))
            end
        end
    ";
    let (radiant, dire) = conformance_failures(workshop_pack(script), workshop_pack(script), 3400);
    assert_eq!((radiant, dire), (0, 0));
}

#[test]
fn current_active_ability_during_a_town_portal_channel_does_not_raise() {
    let script = b"
        local frame, cast = 0, nil
        function Think()
            frame = frame + 1
            local bot = GetBot()
            if bot:GetPlayerID() ~= 0 and bot:GetPlayerID() ~= 5 then return end
            if cast == nil and DotaTime() >= 10 then
                cast = frame
                bot:Action_UseAbilityOnLocation(bot:GetItemInSlot(15), GetTower(GetTeam(), TOWER_MID_1):GetLocation())
            elseif cast and frame > cast and frame <= cast + 60 then
                assert(bot:IsChanneling(), 'the first seat channels its Town Portal')
                local ok, err = pcall(function() return bot:GetCurrentActiveAbility() end)
                assert(ok, 'GetCurrentActiveAbility raised during the channel: ' .. tostring(err))
            end
        end
    ";
    let (radiant, dire) = conformance_failures(workshop_pack(script), workshop_pack(script), 3100);
    assert_eq!((radiant, dire), (0, 0));
}

#[test]
fn town_portal_scroll_stays_in_its_slot_until_the_hero_arrives() {
    let script = b"
        local frame, cast = 0, nil
        function Think()
            frame = frame + 1
            local bot = GetBot()
            if bot:GetPlayerID() ~= 0 and bot:GetPlayerID() ~= 5 then return end
            if cast == nil and DotaTime() >= 10 then
                cast = frame
                bot:Action_UseAbilityOnLocation(bot:GetItemInSlot(15), GetTower(GetTeam(), TOWER_MID_1):GetLocation())
            elseif cast and frame > cast and bot:IsChanneling() then
                local scroll = bot:GetItemInSlot(15)
                assert(scroll ~= nil and scroll:GetName() == 'item_tpscroll', 'the channelled scroll left slot 15')
                assert(scroll:GetCurrentCharges() == 1, 'the channelled scroll lost its charge')
            end
        end
    ";
    let (radiant, dire) = conformance_failures(workshop_pack(script), workshop_pack(script), 3100);
    assert_eq!((radiant, dire), (0, 0));
}

#[test]
fn move_queued_behind_a_town_portal_waits_for_the_teleport() {
    let script = b"
        local frame, cast = 0, nil
        function Think()
            frame = frame + 1
            local bot = GetBot()
            if bot:GetPlayerID() ~= 0 and bot:GetPlayerID() ~= 5 then return end
            local tower = GetTower(GetTeam(), TOWER_MID_1)
            if cast == nil and DotaTime() >= 10 then
                cast = frame
                bot:ActionQueue_UseAbilityOnLocation(bot:GetItemInSlot(15), tower:GetLocation())
                bot:ActionQueue_MoveToLocation(tower:GetLocation() + Vector(300, 0, 0))
            elseif cast and frame == cast + 30 then
                assert(bot:IsChanneling(), 'the queued move broke the Town Portal channel')
            elseif cast and frame == cast + 150 then
                assert(GetUnitToUnitDistance(bot, tower) < 700, 'the hero never teleported: ' .. GetUnitToUnitDistance(bot, tower))
            end
        end
    ";
    let (radiant, dire) = conformance_failures(workshop_pack(script), workshop_pack(script), 3300);
    assert_eq!((radiant, dire), (0, 0));
}

#[test]
fn attack_target_is_nil_while_the_attacker_walks_to_its_target() {
    let script = b"
        local frame, target = 0, nil
        function Think()
            frame = frame + 1
            local bot = GetBot()
            if bot:GetPlayerID() ~= 0 then return end
            if target == nil then
                if DotaTime() < 40 then
                    if frame % 30 == 0 then bot:Action_MoveToLocation(GetLaneFrontLocation(GetTeam(), LANE_MID, -900)) end
                    return
                end
                target = bot:GetNearbyCreeps(1600, true)[1]
                if target then bot:Action_AttackUnit(target, false) end
                return
            end
            if not target:IsNull() and target:IsAlive() and GetUnitToUnitDistance(bot, target) > bot:GetAttackRange() + 150 then
                assert(bot:GetAttackTarget() == nil, 'attack target reported while walking, at ' .. GetUnitToUnitDistance(bot, target))
            end
        end
    ";
    let (radiant, _) = conformance_failures(workshop_pack(script), workshop_pack(script), 4400);
    assert_eq!(radiant, 0);
}
