use crate::support;

use bota_lua::{BotSeat, GcStress, Keys, Limits, LuaTeam, ModuleBank, ScriptKind};
use bota_proto::{HeroId, Order, SlotId, Target, Team};

#[test]
fn modules_share_one_team_cache_while_dofile_is_uncached_and_scopes_survive_gc() {
    for stress in [GcStress::Full, GcStress::Incremental] {
        let (mut local, mut sessions) = support::local(&[Team::Radiant, Team::Dire, Team::Radiant]);
        let mut modules = ModuleBank::new(Limits::DEFAULT);
        modules
            .insert(
                "bots/shared",
                b"local count = 0 return {next = function() count = count + 1 return count end}",
            )
            .expect("module");
        modules
            .insert(
                "bots/uncached",
                b"_G.loaded = (_G.loaded or 0) + 1 return _G.loaded",
            )
            .expect("module");
        let seats = [
            BotSeat {
                slot: SlotId(0),
                hero: HeroId::SHADOW_FIEND,
            },
            BotSeat {
                slot: SlotId(2),
                hero: HeroId::SHADOW_FIEND,
            },
        ];
        let mut lua = LuaTeam::new(
            Team::Radiant,
            &seats,
            Limits::DEFAULT,
            Keys {
                hash: [17, 19],
                random: 23,
            },
        )
        .expect("team");
        lua.set_modules(modules).expect("bounded modules");
        for slot in [0, 2] {
            lua.add_script(
                SlotId(slot),
                ScriptKind::Takeover,
                "module_scope",
                br#"
                local shared = require('team/shared')
                function Think()
                    assert(shared == require('team/shared'))
                    local count = shared.next()
                    local loaded = dofile('bots/uncached')
                    collectgarbage()
                    GetBot():Action_MoveToLocation(Vector(count,loaded,0))
                end
            "#,
            )
            .expect("script");
        }
        lua.set_gc_stress(stress);
        for tick in 0..3 {
            let turn = lua.think(&sessions[0]).expect("think");
            assert!(turn.failures.is_empty(), "{:?}", turn.failures);
            for (index, bot) in turn.bots.iter().enumerate() {
                let Order::Move {
                    target: Target::Pos(position),
                } = bot.orders[0].order
                else {
                    panic!("move")
                };
                assert_eq!(position.x.to_int(), 9216 + tick * 2 + index as i32 + 1);
                assert_eq!(position.y.to_int(), position.x.to_int());
            }
            let streams = local.step(&[&[], &[], &[]]).expect("step");
            for (session, stream) in sessions.iter_mut().zip(streams) {
                support::fold(session, stream);
            }
        }
    }
}

#[test]
fn module_bank_rejects_traversal_and_source_resource_overflows() {
    let limits = Limits::DEFAULT
        .with_module_size(16)
        .with_scripts_size(32)
        .with_module_count(2);
    let mut modules = ModuleBank::new(limits);
    for name in ["../x", "/x", "x\\y", "x:y", ".hidden", "CON", "x/../../y"] {
        let error = modules
            .insert(name, b"return 1")
            .expect_err("confined name");
        assert!(error.to_string().contains("invalid module name"));
    }
    assert!(
        modules
            .insert("large", &[b' '; 17])
            .expect_err("module size")
            .to_string()
            .contains("module source limit")
    );
    modules.insert("one", &[b' '; 16]).expect("first");
    modules.insert("two", &[b' '; 16]).expect("second");
    assert!(
        modules
            .insert("three", b"")
            .expect_err("module count")
            .to_string()
            .contains("module count limit")
    );
    let mut modules = ModuleBank::new(limits.with_module_count(3));
    modules.insert("one", &[b' '; 16]).expect("first");
    modules.insert("two", &[b' '; 16]).expect("second");
    assert!(
        modules
            .insert("three", b"x")
            .expect_err("total source")
            .to_string()
            .contains("total module source limit")
    );
}

#[test]
fn importing_a_bot_transitively_binds_the_module_to_the_active_seat() {
    let (_, sessions) = support::local(&[Team::Radiant, Team::Dire, Team::Radiant]);
    let seats = [0, 2].map(|slot| BotSeat {
        slot: SlotId(slot),
        hero: HeroId::SHADOW_FIEND,
    });
    let mut lua = LuaTeam::new(
        Team::Radiant,
        &seats,
        Limits::DEFAULT,
        Keys {
            hash: [17, 19],
            random: 23,
        },
    )
    .unwrap();
    let mut bank = ModuleBank::new(Limits::DEFAULT);
    bank.insert("capture", b"return GetBot()").unwrap();
    bank.insert("nested", b"return {bot=require('capture')}")
        .unwrap();
    lua.set_modules(bank).unwrap();
    for seat in seats {
        lua.add_script(
            seat.slot,
            ScriptKind::Takeover,
            "scoped",
            br#"
            local nested = require('bots/nested')
            local builtins = require('game/botsinit')
            local exports = builtins.CreateGeneric()
            function Think()
                assert(nested.bot == GetBot() and nested == require('nested'))
                assert(io == nil and os == nil)
                assert(builtins.InitGenericMode({}, {marker=17}).marker == 17)
                assert(builtins.InitGenericAbilityItemUsage({}, {marker=29}).marker == 29)
            end
            return exports
        "#,
        )
        .unwrap();
    }
    lua.set_gc_stress(GcStress::Incremental);
    let turn = lua.think(&sessions[0]).unwrap();
    assert!(turn.failures.is_empty(), "{:?}", turn.failures);
}

#[test]
fn module_scope_rejects_traversal_before_resolving_dotted_names() {
    let (_, sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let mut lua = support::seat_team(
        Team::Radiant,
        SlotId(0),
        HeroId::SHADOW_FIEND,
        Limits::DEFAULT,
        Keys {
            hash: [17, 19],
            random: 23,
        },
    );
    let mut bank = ModuleBank::new(Limits::DEFAULT);
    bank.insert("sub/value", b"return 17").unwrap();
    lua.set_modules(bank).unwrap();
    lua.add_script(SlotId(0), ScriptKind::Takeover, "names", br#"
        function Think()
            assert(require('bots.sub.value') == 17)
            assert(dofile('bots/sub/value.lua') == 17)
            for _,name in ipairs({'../sub/value', '/bots/sub/value','bots/sub/../../sub/value','bots\\sub\\value'}) do
                assert(not pcall(require,name) and not pcall(dofile,name))
            end
        end
    "#).unwrap();
    let turn = lua.think(&sessions[0]).unwrap();
    assert!(turn.failures.is_empty(), "{:?}", turn.failures);
}

#[test]
fn chat_delivery_replaces_a_seat_callback_and_bounds_its_filtered_input() {
    use bota_client_core::Lobby;
    use bota_proto::{Audience, Body, Heard, Line, LobbySlot, MapId, Speaker};
    let mut lua = support::seat_team(
        Team::Radiant,
        SlotId(0),
        HeroId::SHADOW_FIEND,
        Limits::DEFAULT,
        Keys {
            hash: [17, 19],
            random: 23,
        },
    );
    let keys = [HeroId::SHADOW_FIEND, HeroId::AXE];
    let lobby = Lobby {
        slots: [Team::Radiant, Team::Dire]
            .into_iter()
            .enumerate()
            .map(|(i, team)| LobbySlot {
                slot: SlotId(i as u8),
                team,
                name: String::new(),
                role: None,
                hero: None,
                ready: false,
            })
            .collect(),
        heroes: keys.to_vec(),
        same_heroes: false,
        ..Lobby::default()
    };
    lua.set_selection_lobby(MapId(0), &lobby).unwrap();
    lua.add_script(SlotId(0), ScriptKind::HeroSelection, "chat", br#"
        local count = 0
        function Think()
            if count == 0 then
                InstallChatCallback(function() error('replacement failed') end)
                InstallChatCallback(function(line)
                    count = count+1
                    assert(line.player_id == 0 and line.team_only and line.string == tostring(count))
                end)
            else
                assert(count == 7)
                SelectHero(0, 'npc_dota_hero_axe')
            end
        end
    "#).unwrap();
    let line = |slot, text: String| Heard {
        tick: None,
        from: Speaker::Seat(SlotId(slot)),
        line: Line {
            to: Audience::Team,
            body: Body::Text(text),
        },
    };
    assert!(!lua.queue_chat(&line(0, "disabled".to_owned())));
    lua.enable_chat_callbacks().unwrap();
    assert!(lua.select_heroes(0).unwrap().failures.is_empty());
    for number in 1..=7 {
        assert!(lua.queue_chat(&line(0, number.to_string())));
    }
    assert!(lua.queue_chat(&line(1, "wrong side".to_owned())));
    assert!(!lua.queue_chat(&line(0, "overflow".to_owned())));
    let turn = lua.select_heroes(1).unwrap();
    assert!(turn.failures.is_empty(), "{:?}", turn.failures);
    assert_eq!(turn.seats[0].hero, HeroId::AXE);
}
