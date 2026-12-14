//! Dota 7.42a (build 6997) conformance tests from the Round-8 Workshop bots audit.
use crate::{
    dota_conformance::{assert_body_completes, assert_body_completes_as, workshop_team},
    support,
};
use dotaoss_client::{IssuedOrder, Lobby};
use dotaoss_core::{CaptainsModeConfig, DOTA_ID};
use dotaoss_lua::{BotSeat, LuaTeam, ModuleBank, SCRIPT_LIMITS};
use dotaoss_proto::{
    AbilityId, AbilitySlot, Cheat, HeroId, ItemId, MapId, ModifierSpec, Order, RulePreset,
    ServerMsg, SlotId, Target, Team, Vec2,
};
use dotaoss_server::local::LocalLobby;

fn hero(key: &str) -> HeroId {
    dotaoss_core::hero_by_key(key).expect("hero key")
}

fn item(key: &str) -> ItemId {
    dotaoss_core::item_by_key(key).expect("item key")
}

fn ability_slot_of(session: &dotaoss_client::ClientSession, id: AbilityId) -> AbilitySlot {
    let idx = session
        .own_hero()
        .expect("own hero")
        .abilities
        .iter()
        .position(|ab| ab.id == id)
        .expect("ability in hero view");
    AbilitySlot(idx as u8)
}

fn level_six_learned_all(hero_key: &str) -> Vec<dotaoss_client::ClientSession> {
    let h = hero(hero_key);
    let (mut local, mut sessions) =
        support::local_with_modifiers(&[(Team::Radiant, h), (Team::Dire, HeroId::AXE)], Vec::new());
    local.world_mut().cheats = true;
    let lvls = crate::support::issue(
        &mut sessions[0],
        IssuedOrder::hero(Order::Cheat {
            cheat: Cheat::Levels { count: 5 },
        }),
    );
    support::step_accepted(&mut local, &mut sessions, &[&[lvls], &[]]);
    let n_abs = sessions[0]
        .own_hero()
        .expect("hero")
        .abilities
        .len()
        .min(10);
    for s in 0..n_abs {
        if let Ok(order) = support::try_issue(
            &mut sessions[0],
            IssuedOrder::hero(Order::Learn {
                slot: AbilitySlot(s as u8),
            }),
        ) {
            let streams = local.step(&[&[order], &[]]).expect("step learn");
            for (sess, st) in sessions.iter_mut().zip(streams) {
                support::fold(sess, st);
            }
        }
    }
    support::advance_sessions(&mut local, &mut sessions, 2);
    sessions
}

// ============================================================================
// R8-1: Vector & QAngle mutation (__newindex), #Vector (__len), and v*w / v/w
// ============================================================================

#[test]
fn r8_vector_length_mutation_and_componentwise_ops() {
    // Dota 7.42a: #Vector(3, 4, 0) == 5 (Length()), v.x/y/z and v[1..3] mutate in place,
    // unknown field assignment v.foo = 99 is a silent no-op, v*w and v/w are component-wise,
    // and QAngle supports mutating .x/.y/.z in place.
    assert_body_completes(
        r#"
        local v = Vector(3, 4, 0)
        assert(math.abs(#v - 5.0) < 0.001, '#Vector must return Length(), got ' .. tostring(#v))
        v.x = 10
        v.y = 20
        v.z = 30
        assert(v.x == 10 and v.y == 20 and v.z == 30, 'Vector.x/y/z assignment failed')
        v[1] = 11
        v[2] = 22
        v[3] = 33
        assert(v.x == 11 and v.y == 22 and v.z == 33, 'Vector[1..3] assignment failed')
        v.unknown_field = 99
        assert(v.unknown_field == nil, 'unknown Vector field write must be silent no-op')
        local w = Vector(1, 2, 3)
        local d = v / w
        assert(math.abs(d.x - 11) < 0.001 and math.abs(d.y - 11) < 0.001 and math.abs(d.z - 11) < 0.001,
            'Vector / Vector must be component-wise')
        local m = v * w
        assert(math.abs(m.x - 11) < 0.001 and math.abs(m.y - 44) < 0.001 and math.abs(m.z - 99) < 0.001,
            'Vector * Vector must be component-wise')
        local q = QAngle(10, 20, 30)
        q.x = 99
        assert(q.x == 99 and q.y == 20 and q.z == 30, 'QAngle.x assignment failed')
        "#,
    );
}

// ============================================================================
// R8-2: Pack loader (>1 MiB modules, single-file syntax fallback, dkjson, package.path)
// ============================================================================

#[test]
fn r8_workshop_allows_two_megabyte_lua_module() {
    // Dota 7.42a: large Workshop data tables (~2 MiB, e.g. hero/item databases) load cleanly
    // via require(), whereas DotaOSS's 1 MiB module_size limit aborts pack load.
    let mut big = String::with_capacity(2_100_000);
    big.push_str("local M = {\n");
    for i in 0..42_000 {
        big.push_str(&format!(
            "  k{i} = 'abcdefghijklmnopqrstuvwxyz0123456789_{i}',\n"
        ));
    }
    big.push_str("}\nreturn M\n");
    assert!(big.len() > 2_000_000, "test fixture must exceed 2 MiB");

    let mut modules = ModuleBank::new(SCRIPT_LIMITS);
    modules.prepare_workshop();
    modules
        .insert("big_data", big.as_bytes())
        .expect("2 MiB Workshop Lua module must be accepted by SCRIPT_LIMITS");
    modules
        .insert(
            "bot_generic",
            br#"
            local data = require(GetScriptDirectory() .. "/big_data")
            function Think()
                assert(data.k41999 == "abcdefghijklmnopqrstuvwxyz0123456789_41999")
            end
            "#,
        )
        .expect("bot_generic");
    let (_, sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let mut lua = support::seat_team(
        Team::Radiant,
        SlotId(0),
        HeroId::SHADOW_FIEND,
        SCRIPT_LIMITS,
        support::DEFAULT_KEYS,
    );
    lua.set_modules(modules).expect("modules");
    lua.load_pack().expect("pack");
    support::assert_ran_clean(&lua.think(&sessions[0]).expect("think"));
}

#[test]
fn r8_workshop_single_file_syntax_error_falls_back_instead_of_aborting() {
    // Dota 7.42a: a syntax error in item_purchase_luna.lua or mode_ward_generic.lua does not
    // abort the match; Dota skips the broken mode script and falls back to item_purchase_generic.
    let luna = hero("npc_dota_hero_luna");
    let (_, sessions) = support::local_with_modifiers(
        &[(Team::Radiant, luna), (Team::Dire, HeroId::AXE)],
        Vec::new(),
    );
    let mut modules = ModuleBank::new(SCRIPT_LIMITS);
    modules.prepare_workshop();
    modules
        .insert(
            "item_purchase_luna",
            br#"local broken = { "a" "b" } function ItemPurchaseThink() end"#,
        )
        .expect("broken item_purchase_luna");
    modules
        .insert(
            "item_purchase_generic",
            br#"
            function ItemPurchaseThink()
                GetBot():ActionImmediate_PurchaseItem("item_branches")
            end
            "#,
        )
        .expect("item_purchase_generic");
    modules
        .insert(
            "mode_ward_generic",
            b"function GetDesire() return 0 end\nend\n",
        )
        .expect("broken mode_ward_generic");
    modules
        .insert(
            "mode_laning_generic",
            br#"
            function GetDesire() return BOT_MODE_DESIRE_ABSOLUTE end
            function Think() GetBot():Action_MoveToLocation(Vector(100, 200, 0)) end
            "#,
        )
        .expect("mode_laning_generic");

    let mut lua = support::seat_team(
        Team::Radiant,
        SlotId(0),
        luna,
        SCRIPT_LIMITS,
        support::DEFAULT_KEYS,
    );
    lua.set_modules(modules).expect("modules");
    lua.load_pack()
        .expect("single-file syntax errors must not abort pack loading");
    let turn = lua.think(&sessions[0]).expect("think");
    assert!(
        turn.bots[0]
            .orders
            .iter()
            .any(|o| matches!(o.order, Order::Buy { .. })),
        "broken item_purchase_luna must fall back to item_purchase_generic, orders={:?}",
        turn.bots[0].orders
    );
    assert!(
        turn.bots[0]
            .orders
            .iter()
            .any(|o| matches!(o.order, Order::Move { .. })),
        "broken mode_ward_generic must not block mode_laning_generic, orders={:?}",
        turn.bots[0].orders
    );
}

#[test]
fn r8_workshop_ships_game_dkjson_and_non_nil_package_path() {
    // Dota 7.42a: require("game/dkjson") loads the built-in JSON library and package.path is
    // a non-nil string.
    assert_body_completes(
        r#"
        assert(type(package.path) == "string", "package.path must be a string, got " .. type(package.path))
        local json = require("game/dkjson")
        assert(type(json) == "table" and type(json.encode) == "function" and type(json.decode) == "function",
            "require('game/dkjson') must return dkjson table")
        local encoded = json.encode({ a = 1 })
        assert(type(encoded) == "string" and string.find(encoded, '"a"') ~= nil,
            "dkjson.encode failed: " .. tostring(encoded))
        local decoded = json.decode(encoded)
        assert(type(decoded) == "table" and decoded.a == 1, "dkjson.decode round-trip failed")
        "#,
    );
}

// ============================================================================
// R8-3: Ability metadata 127-hero parity (cast range, cast point, channel time,
//       behavior, custom targeting, and level-0 unlearned abilities returning 0)
// ============================================================================

#[test]
fn r8_learned_ability_cast_range_cast_point_and_channel_time_match_dota_742a() {
    // Dota 7.42a (127-hero lvl-6 sweep): directional/AOE spells expose their script cast range
    // (not 0), NO_TARGET AOEs like Berserker's Call expose 0, Crystal Nova/Frostbite expose
    // 0.3s cast point, and Pugna Life Drain / Oracle Fortune's End expose 10.0s / 2.5s channel time.
    let checks: &[(&str, &str)] = &[
        (
            "npc_dota_hero_jakiro",
            r#"
            assert(bot:GetAbilityByName('jakiro_dual_breath'):GetCastRange() == 850,
                'jakiro_dual_breath cast range=' .. bot:GetAbilityByName('jakiro_dual_breath'):GetCastRange())
            assert(bot:GetAbilityByName('jakiro_ice_path'):GetCastRange() == 1100,
                'jakiro_ice_path cast range=' .. bot:GetAbilityByName('jakiro_ice_path'):GetCastRange())
            assert(bot:GetAbilityByName('jakiro_macropyre'):GetCastRange() == 1400,
                'jakiro_macropyre cast range=' .. bot:GetAbilityByName('jakiro_macropyre'):GetCastRange())
            "#,
        ),
        (
            "npc_dota_hero_snapfire",
            "assert(bot:GetAbilityByName('snapfire_scatterblast'):GetCastRange() == 800)",
        ),
        (
            "npc_dota_hero_tusk",
            "assert(bot:GetAbilityByName('tusk_ice_shards'):GetCastRange() == 1400)",
        ),
        (
            "npc_dota_hero_vengefulspirit",
            "assert(bot:GetAbilityByName('vengefulspirit_wave_of_terror'):GetCastRange() == 1400)",
        ),
        (
            "npc_dota_hero_mars",
            "assert(bot:GetAbilityByName('mars_gods_rebuke'):GetCastRange() == 500)",
        ),
        (
            "npc_dota_hero_axe",
            "assert(bot:GetAbilityByName('axe_berserkers_call'):GetCastRange() == 0)",
        ),
        (
            "npc_dota_hero_crystal_maiden",
            r#"
            assert(math.abs(bot:GetAbilityByName('crystal_maiden_crystal_nova'):GetCastPoint() - 0.3) < 0.01)
            assert(math.abs(bot:GetAbilityByName('crystal_maiden_frostbite'):GetCastPoint() - 0.3) < 0.01)
            "#,
        ),
        (
            "npc_dota_hero_pugna",
            "assert(math.abs(bot:GetAbilityByName('pugna_life_drain'):GetChannelTime() - 10.0) < 0.01)",
        ),
        (
            "npc_dota_hero_oracle",
            "assert(math.abs(bot:GetAbilityByName('oracle_fortunes_end'):GetChannelTime() - 2.5) < 0.01)",
        ),
    ];
    for &(hero_key, body) in checks {
        let sessions = level_six_learned_all(hero_key);
        let mut lua = workshop_team(
            Team::Radiant,
            SlotId(0),
            hero(hero_key),
            &format!("function Think()\n local bot = GetBot()\n {body}\nend"),
        );
        support::assert_ran_clean(&lua.think(&sessions[0]).expect("learned metadata think"));
    }
}

#[test]
fn r8_ability_behavior_and_custom_targeting_match_dota_742a() {
    // Dota 7.42a (127-hero sweep): remaining GetBehavior() mismatches missed by R7-5 and
    // ABILITY_TARGET_TEAM_CUSTOM (4) / ABILITY_TARGET_TYPE_CUSTOM (128) targeting bitmasks.
    let beh_cases: &[(&str, &str, u32)] = &[
        ("npc_dota_hero_bane", "bane_nightmare", 1_107_296_264),
        ("npc_dota_hero_puck", "puck_illusory_orb", 1_073_741_840),
        (
            "npc_dota_hero_storm_spirit",
            "storm_spirit_static_remnant",
            16,
        ),
        (
            "npc_dota_hero_troll_warlord",
            "troll_warlord_battle_trance",
            2052,
        ),
        ("npc_dota_hero_tinker", "tinker_keen_teleport", 570_949_852),
    ];
    for &(hero_key, ab_name, want) in beh_cases {
        assert_body_completes_as(
            hero_key,
            &format!(
                "local ab = bot:GetAbilityByName('{ab_name}')
                 assert(ab ~= nil, 'missing {ab_name}')
                 assert(ab:GetBehavior() == {want},
                     '{hero_key} {ab_name} GetBehavior=' .. ab:GetBehavior() .. ' want={want}')"
            ),
        );
    }

    let custom_target_cases: &[(&str, &str, u32, u32)] = &[
        ("npc_dota_hero_pugna", "pugna_decrepify", 4, 128),
        ("npc_dota_hero_riki", "riki_blink_strike", 4, 128),
        (
            "npc_dota_hero_phantom_assassin",
            "phantom_assassin_phantom_strike",
            4,
            128,
        ),
        (
            "npc_dota_hero_vengefulspirit",
            "vengefulspirit_nether_swap",
            4,
            128,
        ),
    ];
    for &(hero_key, ab_name, want_team, want_type) in custom_target_cases {
        assert_body_completes_as(
            hero_key,
            &format!(
                "local ab = bot:GetAbilityByName('{ab_name}')
                 assert(ab ~= nil, 'missing {ab_name}')
                 assert(ab:GetTargetTeam() == {want_team},
                     '{ab_name} GetTargetTeam=' .. ab:GetTargetTeam() .. ' want={want_team}')
                 assert(ab:GetTargetType() == {want_type},
                     '{ab_name} GetTargetType=' .. ab:GetTargetType() .. ' want={want_type}')"
            ),
        );
    }
}

#[test]
fn r8_unlearned_level_zero_abilities_return_zero_for_level_scaled_metadata() {
    // Dota 7.42a (127-hero lvl-1 sweep): unlearned (level 0) abilities return 0 for
    // GetCooldown(), GetManaCost(), GetCastRange(), GetCastPoint(), GetAOERadius(),
    // GetAbilityDamage(), and GetSpecialValueFloat().
    assert_body_completes_as(
        "npc_dota_hero_abaddon",
        r#"
        local coil = bot:GetAbilityByName("abaddon_death_coil")
        local shield = bot:GetAbilityByName("abaddon_aphotic_shield")
        assert(coil:GetLevel() == 0 and shield:GetLevel() == 0, "setup: level 0")
        assert(coil:GetCooldown() == 0, "lvl0 GetCooldown=" .. coil:GetCooldown())
        assert(coil:GetManaCost() == 0, "lvl0 GetManaCost=" .. coil:GetManaCost())
        assert(coil:GetCastRange() == 0, "lvl0 GetCastRange=" .. coil:GetCastRange())
        assert(coil:GetCastPoint() == 0, "lvl0 GetCastPoint=" .. coil:GetCastPoint())
        assert(shield:GetAOERadius() == 0, "lvl0 GetAOERadius=" .. shield:GetAOERadius())
        assert(shield:GetSpecialValueFloat("radius") == 0,
            "lvl0 GetSpecialValueFloat=" .. shield:GetSpecialValueFloat("radius"))
        "#,
    );
}

// ============================================================================
// R8-4: Hero selection & Captains Mode non-raising parity + viewless queries
// ============================================================================

#[test]
fn r8_hero_selection_and_cm_apis_do_not_raise_on_oob_or_nil() {
    // Dota 7.42a: during HERO_SELECTION (All-Pick and Captains Mode), out-of-bounds player IDs
    // and nil hero names never raise: GetSelectedHeroName -> "", IsPlayerInHeroSelectionControl
    // (-1 / GetCMCaptain()) -> false, SelectHero / SetCMCaptain / CMBanHero / CMPickHero -> no-op,
    // IsCMBannedHero(nil) / IsCMPickedHero(0/99, ...) -> false.
    let lobby =
        LocalLobby::with_cm_config(DOTA_ID, 42, CaptainsModeConfig::standard(Team::Radiant))
            .expect("CM LocalLobby");
    let msg: ServerMsg = lobby.state(100);
    let mut public = Lobby::default();
    public.observe(&msg);

    let mut bank = ModuleBank::new(SCRIPT_LIMITS);
    bank.prepare_workshop();
    bank.insert(
        "hero_selection",
        br#"
        function Think()
            assert(GetSelectedHeroName(-1) == "", "GetSelectedHeroName(-1)")
            assert(GetSelectedHeroName(10) == "", "GetSelectedHeroName(10)")
            assert(GetSelectedHeroName(20) == "", "GetSelectedHeroName(20)")
            assert(IsPlayerInHeroSelectionControl(-1) == false, "ctrl(-1)")
            assert(IsPlayerInHeroSelectionControl(GetCMCaptain()) == false, "ctrl(GetCMCaptain()=-1)")
            assert(IsPlayerInHeroSelectionControl(10) == false, "ctrl(10)")
            SelectHero(0, nil)
            SelectHero(15, "npc_dota_hero_axe")
            SetCMCaptain(-1)
            SetCMCaptain(10)
            assert(IsCMBannedHero(nil) == false, "IsCMBannedHero(nil)")
            assert(IsCMPickedHero(0, "npc_dota_hero_axe") == false, "IsCMPickedHero(0, ...)")
            assert(IsCMPickedHero(99, "npc_dota_hero_axe") == false, "IsCMPickedHero(99, ...)")
            assert(IsCMPickedHero(TEAM_RADIANT, nil) == false, "IsCMPickedHero(RAD, nil)")
            CMBanHero(nil)
            CMPickHero(nil)
        end
        "#,
    )
    .expect("hero_selection");
    bank.insert("bot_generic", b"function Think() end")
        .expect("bot_generic");

    let seats: Vec<BotSeat> = (0..5)
        .map(|s| BotSeat {
            slot: SlotId(s),
            hero: HeroId::SHADOW_FIEND,
        })
        .collect();
    let mut lua =
        LuaTeam::new(Team::Radiant, &seats, SCRIPT_LIMITS, support::DEFAULT_KEYS).expect("LuaTeam");
    lua.set_modules(bank).expect("modules");
    lua.load_pack().expect("pack");
    lua.update_selection_lobby(DOTA_ID, RulePreset::CaptainsMode, &public)
        .expect("update lobby");
    let turn = lua.select_heroes(1).expect("select_heroes");
    assert!(
        turn.failures.is_empty(),
        "hero selection & CM edge-case calls must not raise: {:?}",
        turn.failures
    );
}

#[test]
fn r8_world_queries_succeed_during_hero_selection() {
    // Dota 7.42a: GetUnitList, GetWorldBounds, GetShopLocation, GetRuneSpawnLocation, GetAncient,
    // GetTower, and GetNeutralSpawners all succeed during GAME_STATE_HERO_SELECTION without
    // raising "a current view is required".
    let lobby =
        LocalLobby::with_cm_config(DOTA_ID, 42, CaptainsModeConfig::standard(Team::Radiant))
            .expect("CM LocalLobby");
    let msg: ServerMsg = lobby.state(100);
    let mut public = Lobby::default();
    public.observe(&msg);

    let mut bank = ModuleBank::new(SCRIPT_LIMITS);
    bank.prepare_workshop();
    bank.insert(
        "hero_selection",
        br#"
        local _top_units = GetUnitList(UNIT_LIST_ALL)
        assert(type(_top_units) == "table", "top-level GetUnitList")
        function Think()
            assert(type(GetUnitList(UNIT_LIST_ALL)) == "table", "GetUnitList")
            local wb = GetWorldBounds()
            assert(type(wb) == "table" and #wb == 4, "GetWorldBounds")
            assert(GetShopLocation(GetTeam(), SHOP_HOME) ~= nil, "GetShopLocation")
            assert(GetRuneSpawnLocation(0) ~= nil, "GetRuneSpawnLocation")
            local _ = GetAncient(GetTeam())
            local _ = GetTower(GetTeam(), TOWER_MID_1)
            assert(type(GetNeutralSpawners()) == "table", "GetNeutralSpawners")
        end
        "#,
    )
    .expect("hero_selection");
    bank.insert("bot_generic", b"function Think() end")
        .expect("bot_generic");

    let seats: Vec<BotSeat> = (0..5)
        .map(|s| BotSeat {
            slot: SlotId(s),
            hero: HeroId::SHADOW_FIEND,
        })
        .collect();
    let mut lua =
        LuaTeam::new(Team::Radiant, &seats, SCRIPT_LIMITS, support::DEFAULT_KEYS).expect("LuaTeam");
    lua.set_modules(bank).expect("modules");
    lua.load_pack().expect("pack");
    lua.update_selection_lobby(DOTA_ID, RulePreset::CaptainsMode, &public)
        .expect("update lobby");
    let turn = lua.select_heroes(1).expect("select_heroes");
    assert!(
        turn.failures.is_empty(),
        "world queries during hero selection must not raise: {:?}",
        turn.failures
    );
}

// ============================================================================
// R8-5: Hero GetStunDuration, GetSlowDuration, and HasInvisibility (Slark)
// ============================================================================

#[test]
fn r8_get_stun_and_slow_duration_and_slark_invisibility_match_dota_742a() {
    // Dota 7.42a (127-hero lvl-6 sweep): GetStunDuration and GetSlowDuration cover core hero
    // disables/slows (Axe, Bane, Lion, Leshrac, Crystal Maiden, Dazzle, Jakiro, Drow Ranger)
    // and Slark with Shadow Dance learned reports HasInvisibility(false) == true.
    let checks: &[(&str, &str)] = &[
        (
            "npc_dota_hero_axe",
            "assert(math.abs(bot:GetStunDuration(false) - 2.1) < 0.05, 'axe stun=' .. bot:GetStunDuration(false))
             assert(math.abs(bot:GetSlowDuration(false) - 12.0) < 0.05, 'axe slow=' .. bot:GetSlowDuration(false))",
        ),
        (
            "npc_dota_hero_bane",
            "assert(math.abs(bot:GetStunDuration(false) - 4.75) < 0.05, 'bane stun=' .. bot:GetStunDuration(false))",
        ),
        (
            "npc_dota_hero_lion",
            "assert(math.abs(bot:GetStunDuration(false) - 1.3) < 0.05, 'lion stun=' .. bot:GetStunDuration(false))",
        ),
        (
            "npc_dota_hero_leshrac",
            "assert(math.abs(bot:GetStunDuration(false) - 1.7) < 0.05, 'leshrac stun=' .. bot:GetStunDuration(false))",
        ),
        (
            "npc_dota_hero_crystal_maiden",
            "assert(math.abs(bot:GetStunDuration(false) - 1.5) < 0.05, 'cm stun=' .. bot:GetStunDuration(false))
             assert(math.abs(bot:GetSlowDuration(false) - 4.0) < 0.05, 'cm slow=' .. bot:GetSlowDuration(false))",
        ),
        (
            "npc_dota_hero_dazzle",
            "assert(math.abs(bot:GetSlowDuration(false) - 3.5) < 0.05, 'dazzle slow=' .. bot:GetSlowDuration(false))",
        ),
        (
            "npc_dota_hero_jakiro",
            "assert(math.abs(bot:GetSlowDuration(false) - 5.0) < 0.05, 'jakiro slow=' .. bot:GetSlowDuration(false))",
        ),
        (
            "npc_dota_hero_slark",
            "assert(bot:HasInvisibility(false) == true, 'slark HasInvisibility(false) must be true')",
        ),
    ];
    for &(hero_key, body) in checks {
        let sessions = level_six_learned_all(hero_key);
        let mut lua = workshop_team(
            Team::Radiant,
            SlotId(0),
            hero(hero_key),
            &format!("function Think()\n local bot = GetBot()\n {body}\nend"),
        );
        support::assert_ran_clean(&lua.think(&sessions[0]).expect("disable/invis think"));
    }
}

// ============================================================================
// R8-6: Item GetBehavior() bit 256, item:GetToggleState(), item:IsChanneling()
// ============================================================================

#[test]
fn r8_item_get_behavior_does_not_set_spurious_item_bit_256() {
    // Dota 7.42a: item GetBehavior() never sets bit 256 (ABILITY_BEHAVIOR_ITEM): e.g.
    // item_sheepstick == 8, item_black_king_bar == 2052, item_armlet == 4194820.
    let (mut local, mut sessions) = support::local_with_modifiers(
        &[(Team::Radiant, HeroId::AXE), (Team::Dire, HeroId::SVEN)],
        Vec::new(),
    );
    local.world_mut().cheats = true;
    let setup: Vec<_> = ["item_sheepstick", "item_black_king_bar", "item_armlet"]
        .into_iter()
        .map(|name| {
            crate::support::issue(
                &mut sessions[0],
                IssuedOrder::hero(Order::Cheat {
                    cheat: Cheat::Item { item: item(name) },
                }),
            )
        })
        .collect();
    support::step_accepted(&mut local, &mut sessions, &[&setup, &[]]);
    support::advance_sessions(&mut local, &mut sessions, 2);

    let mut lua = workshop_team(
        Team::Radiant,
        SlotId(0),
        HeroId::AXE,
        r#"
        function Think()
            local bot = GetBot()
            for _, name in ipairs({"item_sheepstick", "item_black_king_bar", "item_armlet", "item_tpscroll"}) do
                local s = bot:FindItemSlot(name)
                assert(s >= 0, "missing " .. name)
                local it = bot:GetItemInSlot(s)
                assert(bit.band(it:GetBehavior(), ABILITY_BEHAVIOR_ITEM) == 0,
                    name .. " GetBehavior must not set bit 256, got " .. it:GetBehavior())
            end
        end
        "#,
    );
    support::assert_ran_clean(&lua.think(&sessions[0]).expect("item behavior think"));
}

#[test]
fn r8_item_tpscroll_channeling_reports_is_channeling_true() {
    // Dota 7.42a: while channeling an item (e.g. item_tpscroll / item_meteor_hammer),
    // item:IsChanneling() returns true (DotaOSS checks identity.ability_id() only -> always false).
    let (mut local, mut sessions) = support::local_with_modifiers(
        &[(Team::Radiant, HeroId::AXE), (Team::Dire, HeroId::SVEN)],
        Vec::new(),
    );
    local.world_mut().cheats = true;
    let refresh = crate::support::issue(
        &mut sessions[0],
        IssuedOrder::hero(Order::Cheat {
            cheat: Cheat::Refresh,
        }),
    );
    support::step_accepted(&mut local, &mut sessions, &[&[refresh], &[]]);
    let t1_pos = sessions[0]
        .current()
        .expect("view")
        .units
        .iter()
        .find(|u| u.team == Team::Radiant && u.kind == dotaoss_proto::UnitKind::Tower)
        .expect("radiant tower")
        .pos;
    let cast_tp = crate::support::issue(
        &mut sessions[0],
        IssuedOrder::hero(Order::Use {
            slot: dotaoss_proto::ItemSlot::TOWN_PORTAL,
            target: Target::Pos(t1_pos),
        }),
    );
    support::step_accepted(&mut local, &mut sessions, &[&[cast_tp], &[]]);
    support::advance_sessions(&mut local, &mut sessions, 5);

    let mut lua = workshop_team(
        Team::Radiant,
        SlotId(0),
        HeroId::AXE,
        r#"
        function Think()
            local bot = GetBot()
            assert(bot:IsChanneling(), "setup: bot must be channeling TP")
            local tp = bot:GetItemInSlot(15)
            assert(tp ~= nil and tp:IsChanneling() == true,
                "item_tpscroll:IsChanneling() during TP must be true, got " .. tostring(tp and tp:IsChanneling()))
        end
        "#,
    );
    support::assert_ran_clean(&lua.think(&sessions[0]).expect("tp channeling think"));
}

#[test]
fn r8_item_armlet_toggle_state_tracks_active_unholy_strength() {
    // Dota 7.42a: toggling Armlet ON flips item_armlet:GetToggleState() from false to true.
    let (mut local, mut sessions) = support::local_with_modifiers(
        &[(Team::Radiant, HeroId::AXE), (Team::Dire, HeroId::SVEN)],
        Vec::new(),
    );
    local.world_mut().cheats = true;
    let give_armlet = crate::support::issue(
        &mut sessions[0],
        IssuedOrder::hero(Order::Cheat {
            cheat: Cheat::Item {
                item: item("item_armlet"),
            },
        }),
    );
    support::step_accepted(&mut local, &mut sessions, &[&[give_armlet], &[]]);
    support::advance_sessions(&mut local, &mut sessions, 2);

    let armlet_slot = sessions[0]
        .own_hero()
        .expect("hero")
        .items
        .iter()
        .position(|s| s.is_some_and(|i| i.id == item("item_armlet")))
        .expect("armlet slot");
    let toggle_on = crate::support::issue(
        &mut sessions[0],
        IssuedOrder::hero(Order::Use {
            slot: dotaoss_proto::ItemSlot(armlet_slot as u8),
            target: Target::None,
        }),
    );
    support::step_accepted(&mut local, &mut sessions, &[&[toggle_on], &[]]);
    support::advance_sessions(&mut local, &mut sessions, 3);

    let mut lua_arm = workshop_team(
        Team::Radiant,
        SlotId(0),
        HeroId::AXE,
        r#"
        function Think()
            local bot = GetBot()
            local arm = bot:GetItemInSlot(bot:FindItemSlot("item_armlet"))
            assert(arm ~= nil and arm:GetToggleState() == true,
                "active item_armlet:GetToggleState() must be true, got " .. tostring(arm and arm:GetToggleState()))
        end
        "#,
    );
    support::assert_ran_clean(&lua_arm.think(&sessions[0]).expect("armlet toggle think"));
}

// ============================================================================
// R8-7: mode_watcher_generic (mode 28), lenient team_desires, teammate chat
// ============================================================================

#[test]
fn r8_mode_watcher_generic_is_loaded_and_reports_mode_28() {
    // Dota 7.42a: mode_watcher_generic.lua is loaded and scheduled with active mode 28.
    let (_, sessions) = support::local_on_map(&[Team::Radiant, Team::Dire], MapId(0));
    let mut modules = ModuleBank::new(SCRIPT_LIMITS);
    modules.prepare_workshop();
    modules
        .insert(
            "mode_watcher_generic",
            br#"
            function GetDesire() return BOT_MODE_DESIRE_ABSOLUTE end
            function Think()
                local bot = GetBot()
                assert(bot:GetActiveMode() == 28,
                    "mode_watcher_generic active mode=" .. tostring(bot:GetActiveMode()) .. " want=28")
                bot:Action_MoveToLocation(Vector(128, 256, 0))
            end
            "#,
        )
        .expect("mode_watcher_generic");
    let mut lua = support::default_team(Team::Radiant, SlotId(0), HeroId::SHADOW_FIEND);
    lua.set_modules(modules).expect("modules");
    lua.load_pack().expect("pack");
    let turn = lua.think(&sessions[0]).expect("turn");
    support::assert_ran_clean(&turn);
    assert!(
        turn.bots[0]
            .orders
            .iter()
            .any(|o| matches!(o.order, Order::Move { .. })),
        "mode_watcher_generic Think() must run and emit Move, got {:?}",
        turn.bots[0].orders
    );
}

#[test]
fn r8_team_desires_non_table_and_oob_returns_do_not_fail_callback() {
    // Dota 7.42a: returning a number (0.0), nil, empty table, or out-of-range values from
    // team_desires.lua callbacks does not fail the callback.
    let (_, sessions) = support::local_on_map(&[Team::Radiant, Team::Dire], MapId(0));
    let mut modules = ModuleBank::new(SCRIPT_LIMITS);
    modules.prepare_workshop();
    modules
        .insert(
            "team_desires",
            br#"
            function UpdatePushLaneDesires() return 0.0 end
            function UpdateDefendLaneDesires() return nil end
            function UpdateFarmLaneDesires() return {1.5, -0.5, 0.5} end
            function UpdateRoamDesire() return {} end
            function UpdateRoshanDesire() return "bad" end
            "#,
        )
        .expect("team_desires");
    modules
        .insert("bot_generic", b"function Think() end")
        .expect("bot_generic");
    let mut lua = support::seat_team(
        Team::Radiant,
        SlotId(0),
        HeroId::SHADOW_FIEND,
        SCRIPT_LIMITS,
        support::DEFAULT_KEYS,
    );
    lua.set_modules(modules).expect("modules");
    lua.load_pack().expect("pack");
    let turn = lua.think(&sessions[0]).expect("turn");
    support::assert_ran_clean(&turn);
}

#[test]
fn r8_teammate_chat_does_not_raise() {
    // Dota 7.42a: calling GetTeamMember(2):ActionImmediate_Chat(...) on an allied teammate bot
    // does not raise "chat requires the active bot".
    let (_, sessions) = support::local_with_modifiers(
        &[
            (Team::Radiant, HeroId::AXE),
            (Team::Radiant, HeroId::SVEN),
            (Team::Dire, HeroId::PUCK),
        ],
        Vec::new(),
    );
    let mut modules = ModuleBank::new(SCRIPT_LIMITS);
    modules.prepare_workshop();
    modules
        .insert(
            "bot_generic",
            br#"
            function Think()
                if GetBot():GetPlayerID() == 0 then
                    local mate = GetTeamMember(2)
                    assert(mate ~= nil, "setup: teammate 2 present")
                    mate:ActionImmediate_Chat("hi_teammate", false)
                end
            end
            "#,
        )
        .expect("bot_generic");
    let seats = [
        BotSeat {
            slot: SlotId(0),
            hero: HeroId::AXE,
        },
        BotSeat {
            slot: SlotId(1),
            hero: HeroId::SVEN,
        },
    ];
    let mut lua =
        LuaTeam::new(Team::Radiant, &seats, SCRIPT_LIMITS, support::DEFAULT_KEYS).expect("LuaTeam");
    lua.set_modules(modules).expect("modules");
    lua.load_pack().expect("pack");
    support::assert_ran_clean(&lua.think(&sessions[0]).expect("think"));
}

// ============================================================================
// R8-8: Universal GetAttributeValue, teleport GetAnimActivity, non-raising edge cases
// ============================================================================

#[test]
fn r8_get_attribute_value_universal_and_oob_returns_neg_one() {
    // Dota 7.42a: GetAttributeValue(3 / ATTRIBUTE_ALL) on a Universal hero (and -1 / 4) returns
    // -1 without raising "integer within bounds expected".
    assert_body_completes_as(
        "npc_dota_hero_bane",
        r#"
        assert(bot:GetPrimaryAttribute() == 3, "setup: Bane is Universal (3)")
        assert(bot:GetAttributeValue(bot:GetPrimaryAttribute()) == -1,
            "GetAttributeValue(3) must return -1")
        assert(bot:GetAttributeValue(-1) == -1, "GetAttributeValue(-1) must return -1")
        assert(bot:GetAttributeValue(4) == -1, "GetAttributeValue(4) must return -1")
        "#,
    );
}

#[test]
fn r8_get_anim_activity_during_teleport_returns_activity_idle() {
    // Dota 7.42a: bot:GetAnimActivity() while channeling Town Portal Scroll returns
    // ACTIVITY_IDLE (1500) without raising "teleport activity has no reference mapping".
    let (mut local, mut sessions) = support::local_with_modifiers(
        &[(Team::Radiant, HeroId::AXE), (Team::Dire, HeroId::SVEN)],
        Vec::new(),
    );
    local.world_mut().cheats = true;
    let refresh = crate::support::issue(
        &mut sessions[0],
        IssuedOrder::hero(Order::Cheat {
            cheat: Cheat::Refresh,
        }),
    );
    support::step_accepted(&mut local, &mut sessions, &[&[refresh], &[]]);
    let t1_pos = sessions[0]
        .current()
        .expect("view")
        .units
        .iter()
        .find(|u| u.team == Team::Radiant && u.kind == dotaoss_proto::UnitKind::Tower)
        .expect("radiant tower")
        .pos;
    let cast_tp = crate::support::issue(
        &mut sessions[0],
        IssuedOrder::hero(Order::Use {
            slot: dotaoss_proto::ItemSlot::TOWN_PORTAL,
            target: Target::Pos(t1_pos),
        }),
    );
    support::step_accepted(&mut local, &mut sessions, &[&[cast_tp], &[]]);
    support::advance_sessions(&mut local, &mut sessions, 5);

    let mut lua = workshop_team(
        Team::Radiant,
        SlotId(0),
        HeroId::AXE,
        r#"
        function Think()
            local bot = GetBot()
            assert(bot:IsChanneling(), "setup: bot must be channeling TP")
            assert(bot:GetAnimActivity() == ACTIVITY_IDLE,
                "GetAnimActivity during TP=" .. tostring(bot:GetAnimActivity()) .. " want=" .. ACTIVITY_IDLE)
        end
        "#,
    );
    support::assert_ran_clean(&lua.think(&sessions[0]).expect("tp activity think"));
}

#[test]
fn r8_workshop_non_raising_shop_desire_facing_swap_courier_and_rune_edge_cases() {
    // Dota 7.42a: nil/out-of-range arguments to shop, lane desire, facing, swap, courier state,
    // and rune queries return safe defaults without raising.
    assert_body_completes(
        r#"
        assert(IsItemPurchasedFromSideShop(nil) == false, "SideShop(nil)")
        assert(IsItemPurchasedFromSecretShop(nil) == false, "SecretShop(nil)")
        assert(GetItemCost(nil) == 0, "GetItemCost(nil)")
        assert(GetItemStockCount(nil) == 0, "GetItemStockCount(nil)")
        assert(GetPushLaneDesire(0) == 0 and GetPushLaneDesire(99) == 0, "GetPushLaneDesire(0/99)")
        assert(GetDefendLaneDesire(0) == 0 and GetDefendLaneDesire(99) == 0, "GetDefendLaneDesire(0/99)")
        assert(type(bot:IsFacingLocation(bot:GetLocation() + Vector(100, 0, 0), 360)) == "boolean", "IsFacingLocation(360)")
        assert(type(bot:IsFacingLocation(bot:GetLocation() + Vector(100, 0, 0), -5)) == "boolean", "IsFacingLocation(-5)")
        bot:ActionImmediate_SwapItems(-1, 0)
        bot:ActionImmediate_SwapItems(0, 99)
        assert(GetCourierState(bot) == -1, "GetCourierState(hero) must return -1, got " .. tostring(GetCourierState(bot)))
        assert(GetRuneStatus(99) == 0, "GetRuneStatus(99)")
        assert(GetRuneType(99) == -1, "GetRuneType(99)")
        local rloc = GetRuneSpawnLocation(99)
        assert(rloc ~= nil and rloc.x == 0 and rloc.y == 0, "GetRuneSpawnLocation(99)")
        "#,
    );
}

// ============================================================================
// R8-9: Dead-ally & dead-courier parity + FindAoELocation self-inclusion
// ============================================================================

#[test]
fn r8_dead_courier_purchase_item_returns_status_instead_of_raising() {
    // Dota 7.42a: calling dead_courier:ActionImmediate_PurchaseItem(...) on the active bot's own
    // dead courier never raises "action requires the active bot"; it returns
    // PURCHASE_ITEM_NOT_AT_SECRET_SHOP (62) for Secret Shop items and PURCHASE_ITEM_SUCCESS (-1)
    // for home-shop items.
    let (mut local, mut sessions) = support::local_with_modifiers(
        &[(Team::Radiant, HeroId::LINA), (Team::Dire, HeroId::SVEN)],
        Vec::new(),
    );
    let mut lua = workshop_team(
        Team::Radiant,
        SlotId(0),
        HeroId::LINA,
        r#"
        local seen_alive = false
        function Think()
            local c = GetCourierForPlayer(GetBot():GetPlayerID())
            assert(c ~= nil, "setup: courier handle must exist")
            if c:IsAlive() then
                seen_alive = true
            else
                assert(seen_alive, "setup: saw courier alive before death")
                assert(GetCourierState(c) == COURIER_STATE_DEAD, "setup: dead courier state")
                local res_sec = c:ActionImmediate_PurchaseItem("item_energy_booster")
                assert(res_sec == PURCHASE_ITEM_NOT_AT_SECRET_SHOP,
                    "dead courier secret-shop buy=" .. tostring(res_sec) .. " want=" .. PURCHASE_ITEM_NOT_AT_SECRET_SHOP)
                local res_home = c:ActionImmediate_PurchaseItem("item_branches")
                assert(res_home == PURCHASE_ITEM_SUCCESS,
                    "dead courier home-shop buy=" .. tostring(res_home) .. " want=" .. PURCHASE_ITEM_SUCCESS)
            end
        end
        "#,
    );
    let world = local.world_mut();
    world.cheats = true;
    world.cheat(
        SlotId(0),
        None,
        Cheat::Gold { amount: 2000 },
        &mut Vec::new(),
    );
    world.cheat(SlotId(0), None, Cheat::StartGame, &mut Vec::new());
    let courier = world.seats[0].courier.expect("radiant courier");
    let dire = world.seats[1].unit.expect("dire hero");
    let at = world.transform.get(dire).expect("dire pos").pos + Vec2::from_ints(100, 0);
    world.transform.get_mut(courier).expect("courier pos").pos = at;
    world.forget_walk(courier);
    world.settle();
    support::advance_sessions(&mut local, &mut sessions, 2);
    support::assert_ran_clean(&lua.think(&sessions[0]).expect("alive think"));

    let seen = sessions[1]
        .current()
        .expect("dire view")
        .units
        .iter()
        .find(|unit| unit.kind == dotaoss_proto::UnitKind::Courier && unit.owner == Some(SlotId(0)))
        .expect("radiant courier visible to dire")
        .id;
    let attack = IssuedOrder::hero(Order::Attack {
        target: Target::Unit(seen),
    });
    support::step_issued(&mut local, &mut sessions, 1, &[attack]);
    let mut fell = false;
    for _ in 0..300 {
        support::advance_sessions(&mut local, &mut sessions, 1);
        if local.world_mut().seats[0].courier_left > 0 {
            fell = true;
            support::assert_ran_clean(&lua.think(&sessions[0]).expect("dead courier buy think"));
            break;
        }
    }
    assert!(fell, "setup: radiant courier must die");
}

#[test]
fn r8_dead_ally_queries_return_safe_tables_and_positions_instead_of_nil() {
    // Dota 7.42a: on a dead allied hero handle, GetIncomingTrackingProjectiles() and
    // GetNearbyTrees() return {}, GetExtrapolatedLocation() returns a Vector, and
    // DistanceFromSecretShop() returns a number (never nil).
    let (mut local, mut sessions) = support::local_with_modifiers(
        &[
            (Team::Radiant, HeroId::PUCK),
            (Team::Radiant, HeroId::SVEN),
            (Team::Dire, HeroId::AXE),
        ],
        Vec::new(),
    );
    local.world_mut().cheats = true;
    let dire_fountain =
        dotaoss_core::fountain_pos(local.world().map, Team::Dire) + Vec2::from_ints(-400, -400);
    let kill_sven: Vec<_> = [
        IssuedOrder::hero(Order::Cheat {
            cheat: Cheat::Teleport { at: dire_fountain },
        }),
        IssuedOrder::hero(Order::Cheat {
            cheat: Cheat::ApplyModifier {
                target: Target::None,
                spec: ModifierSpec {
                    max_hp: ModifierSpec::MIN_SCALE,
                    ..ModifierSpec::NOMINAL
                },
                ticks: 1000,
            },
        }),
    ]
    .into_iter()
    .map(|o| crate::support::issue(&mut sessions[1], o))
    .collect();
    support::step_accepted(&mut local, &mut sessions, &[&[], &kill_sven, &[]]);
    for _ in 0..180 {
        support::advance_sessions(&mut local, &mut sessions, 1);
        if sessions[0]
            .current()
            .expect("view")
            .player(SlotId(1))
            .is_some_and(|p| p.respawn_left > 0)
        {
            break;
        }
    }
    assert!(
        sessions[0]
            .current()
            .expect("view")
            .player(SlotId(1))
            .is_some_and(|p| p.respawn_left > 0),
        "setup: allied Sven must be dead"
    );

    let mut lua = workshop_team(
        Team::Radiant,
        SlotId(0),
        HeroId::PUCK,
        r#"
        function Think()
            local ally = GetTeamMember(2)
            assert(ally ~= nil and not ally:IsAlive(), "setup: dead ally handle")
            assert(type(ally:GetIncomingTrackingProjectiles()) == "table",
                "dead ally GetIncomingTrackingProjectiles must return table")
            assert(type(ally:GetNearbyTrees(500)) == "table",
                "dead ally GetNearbyTrees must return table")
            assert(ally:GetExtrapolatedLocation(1.0) ~= nil,
                "dead ally GetExtrapolatedLocation must return Vector")
            assert(type(ally:DistanceFromSecretShop()) == "number",
                "dead ally DistanceFromSecretShop must return number")
        end
        "#,
    );
    support::assert_ran_clean(&lua.think(&sessions[0]).expect("dead ally think"));
}

#[test]
fn r8_find_aoe_location_allies_includes_caster() {
    // Dota 7.42a: FindAoELocation(false, true, ...) counts the casting bot itself among allied
    // heroes inside the AoE circle (e.g. count == 2 when caster + 1 ally stand together).
    let (_, sessions) = support::local_with_modifiers(
        &[
            (Team::Radiant, HeroId::AXE),
            (Team::Radiant, HeroId::SVEN),
            (Team::Dire, HeroId::PUCK),
        ],
        Vec::new(),
    );
    let mut lua = workshop_team(
        Team::Radiant,
        SlotId(0),
        HeroId::AXE,
        r#"
        function Think()
            local bot = GetBot()
            local res = bot:FindAoELocation(false, true, bot:GetLocation(), 600, 400, 0, 0)
            assert(res.count == 2,
                "FindAoELocation(allies, heroes) must include self: got count=" .. tostring(res.count) .. " want=2")
        end
        "#,
    );
    support::assert_ran_clean(&lua.think(&sessions[0]).expect("aoe self think"));
}

// ============================================================================
// R8-10: GetAvoidanceZones() exposes Disruptor Static Storm & Sniper Shrapnel
// ============================================================================

#[test]
fn r8_get_avoidance_zones_exposes_enemy_static_storm_and_shrapnel() {
    // Dota 7.42a: GetAvoidanceZones() includes active visible enemy Disruptor Static Storm
    // (radius ~650) and Sniper Shrapnel (radius ~400), whereas DotaOSS omits both from GroundZoneView.
    let disruptor = hero("npc_dota_hero_disruptor");
    let sniper = hero("npc_dota_hero_sniper");
    let (mut local, mut sessions) = support::local_with_modifiers(
        &[
            (Team::Radiant, HeroId::ALCHEMIST),
            (Team::Dire, disruptor),
            (Team::Dire, sniper),
        ],
        Vec::new(),
    );
    local.world_mut().cheats = true;
    let at = support::OPEN_MID;
    let setup0 = crate::support::issue(
        &mut sessions[0],
        IssuedOrder::hero(Order::Cheat {
            cheat: Cheat::Teleport { at },
        }),
    );
    let setup1: Vec<_> = [
        IssuedOrder::hero(Order::Cheat {
            cheat: Cheat::Teleport {
                at: at + Vec2::from_ints(350, 0),
            },
        }),
        IssuedOrder::hero(Order::Cheat {
            cheat: Cheat::Levels { count: 5 },
        }),
    ]
    .into_iter()
    .map(|o| crate::support::issue(&mut sessions[1], o))
    .collect();
    let setup2 = crate::support::issue(
        &mut sessions[2],
        IssuedOrder::hero(Order::Cheat {
            cheat: Cheat::Teleport {
                at: at + Vec2::from_ints(350, 120),
            },
        }),
    );
    support::step_accepted(&mut local, &mut sessions, &[&[setup0], &setup1, &[setup2]]);
    support::advance_sessions(&mut local, &mut sessions, 2);

    let storm_slot = ability_slot_of(&sessions[1], AbilityId::STATIC_STORM);
    let shrap_slot = ability_slot_of(&sessions[2], AbilityId::SHRAPNEL);
    let learn1 = crate::support::issue(
        &mut sessions[1],
        IssuedOrder::hero(Order::Learn { slot: storm_slot }),
    );
    let learn2 = crate::support::issue(
        &mut sessions[2],
        IssuedOrder::hero(Order::Learn { slot: shrap_slot }),
    );
    support::step_accepted(&mut local, &mut sessions, &[&[], &[learn1], &[learn2]]);
    support::advance_sessions(&mut local, &mut sessions, 1);

    let cast1 = crate::support::issue(
        &mut sessions[1],
        IssuedOrder::hero(Order::Cast {
            slot: storm_slot,
            target: Target::Pos(at),
        }),
    );
    let cast2 = crate::support::issue(
        &mut sessions[2],
        IssuedOrder::hero(Order::Cast {
            slot: shrap_slot,
            target: Target::Pos(at + Vec2::from_ints(80, 0)),
        }),
    );
    support::step_accepted(&mut local, &mut sessions, &[&[], &[cast1], &[cast2]]);
    support::advance_sessions(&mut local, &mut sessions, 45);

    let mut lua = workshop_team(
        Team::Radiant,
        SlotId(0),
        HeroId::ALCHEMIST,
        r#"
        function Think()
            local zs = GetAvoidanceZones()
            local saw_storm, saw_shrap = false, false
            for i = 1, #zs do
                local name = zs[i].ability and zs[i].ability:GetName() or ""
                if name == "disruptor_static_storm" then saw_storm = true end
                if name == "sniper_shrapnel" then saw_shrap = true end
            end
            assert(saw_storm, "GetAvoidanceZones() missing active enemy disruptor_static_storm (count=" .. #zs .. ")")
            assert(saw_shrap, "GetAvoidanceZones() missing active enemy sniper_shrapnel (count=" .. #zs .. ")")
        end
        "#,
    );
    support::assert_ran_clean(&lua.think(&sessions[0]).expect("avoidance think"));
}

// ============================================================================
// R8-11: ActionQueue_PickUpRune queue tracking, melee projectile speed 900,
//        and Dota _G Script_RandomFloat / RandomFloatWrapper / Script_RemapVal
// ============================================================================

#[test]
fn r8_action_queue_pick_up_rune_enters_bot_action_queue() {
    // Dota 7.42a: queueing ActionQueue_PickUpRune behind an active Move enters the bot action
    // queue (NumQueuedActions() >= 1), whereas DotaOSS bypasses BotActions leaving queue == 0.
    let (mut local, mut sessions) = support::local_on_map(&[Team::Radiant, Team::Dire], DOTA_ID);
    local.world_mut().cheats = true;
    let start = crate::support::issue(
        &mut sessions[0],
        IssuedOrder::hero(Order::Cheat {
            cheat: Cheat::StartGame,
        }),
    );
    support::step_accepted(&mut local, &mut sessions, &[&[start], &[]]);
    support::advance_sessions(&mut local, &mut sessions, 5);

    let rune_pos = local.world().map.rune_spots[2].at;
    let tp = crate::support::issue(
        &mut sessions[0],
        IssuedOrder::hero(Order::Cheat {
            cheat: Cheat::Teleport {
                at: rune_pos + Vec2::from_ints(300, 0),
            },
        }),
    );
    support::step_accepted(&mut local, &mut sessions, &[&[tp], &[]]);
    support::advance_sessions(&mut local, &mut sessions, 5);

    let mut lua = workshop_team(
        Team::Radiant,
        SlotId(0),
        HeroId::SHADOW_FIEND,
        r#"
        function Think()
            local bot = GetBot()
            local avail = nil
            for r = 0, 5 do
                if GetRuneStatus(r) == RUNE_STATUS_AVAILABLE then
                    avail = r
                    break
                end
            end
            assert(avail ~= nil, "setup: at least one visible rune must be available")
            bot:Action_MoveToLocation(bot:GetLocation() + Vector(300, 0, 0))
            bot:ActionQueue_PickUpRune(avail)
            assert(bot:NumQueuedActions() >= 1,
                "ActionQueue_PickUpRune must enter BotActions queue, got NumQueuedActions()=" .. bot:NumQueuedActions())
        end
        "#,
    );
    support::assert_ran_clean(&lua.think(&sessions[0]).expect("rune queue think"));
}

#[test]
fn r8_melee_hero_attack_projectile_speed_is_900_and_script_random_globals_exist() {
    // Dota 7.42a: all 51 melee heroes report GetAttackProjectileSpeed() == 900 (not 0), and
    // _G exposes Script_RandomFloat, RandomFloatWrapper, and Script_RemapVal.
    assert_body_completes_as(
        "npc_dota_hero_axe",
        r#"
        assert(bot:GetAttackProjectileSpeed() == 900,
            "melee GetAttackProjectileSpeed()=" .. bot:GetAttackProjectileSpeed() .. " want=900")
        assert(type(Script_RandomFloat) == "function", "missing Script_RandomFloat")
        assert(type(RandomFloatWrapper) == "function", "missing RandomFloatWrapper")
        assert(type(Script_RemapVal) == "function", "missing Script_RemapVal")
        local f1 = Script_RandomFloat(1.5, 3.5)
        local f2 = RandomFloatWrapper(1.5, 3.5)
        assert(f1 >= 1.5 and f1 <= 3.5, "Script_RandomFloat out of range: " .. tostring(f1))
        assert(f2 >= 1.5 and f2 <= 3.5, "RandomFloatWrapper out of range: " .. tostring(f2))
        assert(math.abs(Script_RemapVal(0.5, 0, 1, 10, 20) - 15.0) < 0.001, "Script_RemapVal failed")
        "#,
    );
}
