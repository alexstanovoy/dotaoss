//! Dota 7.42a (build 6997) conformance tests from the Round-9 Workshop bots audit.
use crate::{
    dota_conformance::{assert_body_completes_as, workshop_team},
    support,
};
use dotaoss_client::IssuedOrder;
use dotaoss_core::DOTA_ID;
use dotaoss_lua::{ModuleBank, SCRIPT_LIMITS};
use dotaoss_proto::{AbilitySlot, Cheat, HeroId, ModifierSpec, Order, SlotId, Target, Team, Vec2};

fn hero(key: &str) -> HeroId {
    dotaoss_core::hero_by_key(key).expect("hero key")
}

fn level_six_learned_all(hero_key: &str) -> Vec<dotaoss_client::ClientSession> {
    let h = hero(hero_key);
    let opp = if h == HeroId::AXE {
        HeroId::SVEN
    } else {
        HeroId::AXE
    };
    let (mut local, mut sessions) =
        support::local_with_modifiers(&[(Team::Radiant, h), (Team::Dire, opp)], Vec::new());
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

fn run_workshop_on_session(session: &dotaoss_client::ClientSession, hero_key: &str, body: &str) {
    let source = format!("function Think()\n  local bot = GetBot()\n  {body}\nend\n");
    let mut lua = workshop_team(Team::Radiant, SlotId(0), hero(hero_key), &source);
    let turn = lua.think(session).expect("workshop think");
    support::assert_ran_clean(&turn);
}

// ============================================================================
// R9-1: ActionImmediate_Chat from team hooks (current_slot == None) must not panic
// ============================================================================

#[test]
fn r9_1_action_immediate_chat_from_team_hooks_does_not_panic() {
    // Live Dota 7.42a (r9_probe): calling GetTeamMember(1):ActionImmediate_Chat(...) from
    // hero_selection.lua UpdateLaneAssignments() and team_desires.lua TeamThink() (where
    // GetBot() == nil) does not crash and does not raise a Lua error.
    let (_local, sessions) = support::local_on_map(&[Team::Radiant, Team::Dire], DOTA_ID);
    let mut modules = ModuleBank::new(SCRIPT_LIMITS);
    modules.prepare_workshop();
    modules
        .insert(
            "hero_selection",
            br#"
            function UpdateLaneAssignments()
                local m = GetTeamMember(1)
                assert(m ~= nil, "expected teammate handle in UpdateLaneAssignments")
                m:ActionImmediate_Chat("hi_from_ula", false)
                return { [1] = LANE_MID }
            end
            "#,
        )
        .expect("hero_selection");
    modules
        .insert(
            "team_desires",
            br#"
            function TeamThink()
                local m = GetTeamMember(1)
                assert(m ~= nil, "expected teammate handle in TeamThink")
                m:ActionImmediate_Chat("hi_from_team_think", false)
            end
            "#,
        )
        .expect("team_desires");
    modules
        .insert("bot_generic", b"function Think() end\n")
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
    let turn = lua.think(&sessions[0]).expect("team think must not panic");
    support::assert_ran_clean(&turn);
}

// ============================================================================
// R9-2: Workshop GetRespawnTime() returns full respawn duration alive and dead
// ============================================================================

#[test]
fn r9_2_workshop_get_respawn_time_returns_full_duration_alive_and_dead() {
    // Live Dota 7.42a (r9_probe4): GetRespawnTime() returns 12 at level 1 alive, 26 at level 6
    // alive, and remains 26 throughout death (does not count down to 0).
    let (mut local, mut sessions) = support::local_with_modifiers(
        &[
            (Team::Radiant, HeroId::SAND_KING),
            (Team::Dire, HeroId::AXE),
        ],
        Vec::new(),
    );
    local.world_mut().cheats = true;

    run_workshop_on_session(
        &sessions[0],
        "npc_dota_hero_sand_king",
        r#"
        assert(bot:IsAlive(), "setup: alive")
        assert(bot:GetRespawnTime() == 12,
            "alive lvl1 GetRespawnTime=" .. bot:GetRespawnTime() .. " want=12")
        "#,
    );

    let lvls = crate::support::issue(
        &mut sessions[0],
        IssuedOrder::hero(Order::Cheat {
            cheat: Cheat::Levels { count: 5 },
        }),
    );
    support::step_accepted(&mut local, &mut sessions, &[&[lvls], &[]]);
    run_workshop_on_session(
        &sessions[0],
        "npc_dota_hero_sand_king",
        r#"
        assert(bot:GetLevel() == 6 and bot:IsAlive(), "setup: lvl 6 alive")
        assert(bot:GetRespawnTime() == 26,
            "alive lvl6 GetRespawnTime=" .. bot:GetRespawnTime() .. " want=26")
        "#,
    );

    // Kill the hero in Dire fountain and advance 90 ticks (3 seconds): GetRespawnTime() stays 26.
    let dire_fountain =
        dotaoss_core::fountain_pos(local.world().map, Team::Dire) + Vec2::from_ints(-400, -400);
    let tp = crate::support::issue(
        &mut sessions[0],
        IssuedOrder::hero(Order::Cheat {
            cheat: Cheat::Teleport { at: dire_fountain },
        }),
    );
    let frail = crate::support::issue(
        &mut sessions[0],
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
    );
    support::step_accepted(&mut local, &mut sessions, &[&[tp, frail], &[]]);
    for _ in 0..180 {
        support::advance_sessions(&mut local, &mut sessions, 1);
        if sessions[0]
            .current()
            .expect("view")
            .player(SlotId(0))
            .is_some_and(|p| p.respawn_left > 0)
        {
            break;
        }
    }
    support::advance_sessions(&mut local, &mut sessions, 90);
    run_workshop_on_session(
        &sessions[0],
        "npc_dota_hero_sand_king",
        r#"
        assert(not bot:IsAlive(), "setup: dead")
        assert(bot:GetRespawnTime() == 26,
            "dead lvl6 (+3s) GetRespawnTime=" .. bot:GetRespawnTime() .. " want=26")
        "#,
    );
}

// ============================================================================
// R9-3: Melee GetAttackProjectileSpeed() returns 0 for the 11 Dota 7.42a 0-speed heroes
// ============================================================================

#[test]
fn r9_3_melee_get_attack_projectile_speed_distinguishes_zero_and_900() {
    // Live Dota 7.42a 127-hero sweep: 47 melee heroes report 900 (e.g. axe, abaddon), while
    // 11 melee heroes explicitly report 0.
    for key in [
        "npc_dota_hero_antimage",
        "npc_dota_hero_beastmaster",
        "npc_dota_hero_earthshaker",
        "npc_dota_hero_juggernaut",
        "npc_dota_hero_largo",
        "npc_dota_hero_marci",
        "npc_dota_hero_pudge",
        "npc_dota_hero_skeleton_king",
        "npc_dota_hero_slardar",
        "npc_dota_hero_slark",
        "npc_dota_hero_sven",
    ] {
        assert_body_completes_as(
            key,
            &format!(
                r#"assert(bot:GetAttackProjectileSpeed() == 0,
                    "{key} GetAttackProjectileSpeed=" .. bot:GetAttackProjectileSpeed() .. " want=0")"#
            ),
        );
    }
    for key in ["npc_dota_hero_axe", "npc_dota_hero_abaddon"] {
        assert_body_completes_as(
            key,
            &format!(
                r#"assert(bot:GetAttackProjectileSpeed() == 900,
                    "{key} GetAttackProjectileSpeed=" .. bot:GetAttackProjectileSpeed() .. " want=900")"#
            ),
        );
    }
}

// ============================================================================
// R9-4: Workshop HasBlink / HasSilence / HasInvisibility / HasMinistunOnAttack parity
// ============================================================================

#[test]
fn r9_4_workshop_has_blink_silence_invisibility_ministun_match_dota_742a() {
    // Live Dota 7.42a 127-hero sweep + r9_probe3/r9_probe4:
    // - HasBlink: only antimage_blink, queenofpain_blink (not riki_blink_strike, not items).
    // - HasSilence: 9 exact abilities (not skywrath/bloodseeker/grimstroke/huskar/muerta/items).
    // - HasInvisibility: 6 exact abilities (not clinkz/nyx/pa/riki/treant/visage/items).
    // - HasMinistunOnAttack: always false (not faceless_void/slardar/spirit_breaker/items).
    let riki = level_six_learned_all("npc_dota_hero_riki");
    run_workshop_on_session(
        &riki[0],
        "npc_dota_hero_riki",
        r#"
        assert(not bot:HasBlink(false), "riki HasBlink must be false")
        assert(not bot:HasInvisibility(false), "riki HasInvisibility must be false")
        assert(bot:HasSilence(false), "riki HasSilence must be true")
        "#,
    );

    let sky = level_six_learned_all("npc_dota_hero_skywrath_mage");
    run_workshop_on_session(
        &sky[0],
        "npc_dota_hero_skywrath_mage",
        r#"assert(not bot:HasSilence(false), "skywrath HasSilence must be false")"#,
    );

    let clinkz = level_six_learned_all("npc_dota_hero_clinkz");
    run_workshop_on_session(
        &clinkz[0],
        "npc_dota_hero_clinkz",
        r#"assert(not bot:HasInvisibility(false), "clinkz HasInvisibility must be false")"#,
    );

    let void_s = level_six_learned_all("npc_dota_hero_faceless_void");
    run_workshop_on_session(
        &void_s[0],
        "npc_dota_hero_faceless_void",
        r#"assert(not bot:HasMinistunOnAttack(), "faceless_void HasMinistunOnAttack must be false")"#,
    );

    let sk = level_six_learned_all("npc_dota_hero_sand_king");
    run_workshop_on_session(
        &sk[0],
        "npc_dota_hero_sand_king",
        r#"assert(bot:HasInvisibility(false), "sand_king HasInvisibility must be true")"#,
    );

    // Purchased items (blink, orchid, shadow blade, basher) do not flip any of the 4 predicates in Dota 7.42a.
    let (mut local, mut sessions) = support::local_with_modifiers(
        &[
            (Team::Radiant, HeroId::SHADOW_FIEND),
            (Team::Dire, HeroId::AXE),
        ],
        Vec::new(),
    );
    local.world_mut().cheats = true;
    let gold = crate::support::issue(
        &mut sessions[0],
        IssuedOrder::hero(Order::Cheat {
            cheat: Cheat::Gold { amount: 20_000 },
        }),
    );
    support::step_accepted(&mut local, &mut sessions, &[&[gold], &[]]);
    for item_key in [
        "item_blink",
        "item_orchid",
        "item_invis_sword",
        "item_basher",
    ] {
        let item_id = dotaoss_core::item_by_key(item_key).expect("item key");
        let buy = crate::support::issue(
            &mut sessions[0],
            IssuedOrder::hero(Order::Buy { item: item_id }),
        );
        support::step_accepted(&mut local, &mut sessions, &[&[buy], &[]]);
    }
    run_workshop_on_session(
        &sessions[0],
        "npc_dota_hero_nevermore",
        r#"
        assert(bot:FindItemSlot("item_blink") >= 0, "setup: has blink")
        assert(not bot:HasBlink(false), "item_blink must not make HasBlink true in Workshop")
        assert(not bot:HasSilence(false), "item_orchid must not make HasSilence true in Workshop")
        assert(not bot:HasInvisibility(false), "item_invis_sword must not make HasInvisibility true in Workshop")
        assert(not bot:HasMinistunOnAttack(), "item_basher must not make HasMinistunOnAttack true in Workshop")
        "#,
    );
}

// ============================================================================
// R9-5: Exact GetSpecialValue*, GetDuration(), and GetAbilityDamage() in Workshop mode
// ============================================================================

#[test]
fn r9_5_workshop_exact_special_value_duration_and_ability_damage() {
    // Live Dota 7.42a (r9_probe + r9_probe2 + 127-hero sweep):
    // - GetSpecialValueInt/Float does exact AbilityValues lookup (no fuzzy alias invention).
    // - GetDuration() reads only AbilityDuration (0 when unlearned or absent).
    // - GetAbilityDamage() reads only AbilityDamage (plus lion_finger_of_death override).
    let pudge = level_six_learned_all("npc_dota_hero_pudge");
    run_workshop_on_session(
        &pudge[0],
        "npc_dota_hero_pudge",
        r#"
        local hook = bot:GetAbilityByName("pudge_meat_hook")
        assert(hook:GetLevel() >= 1, "setup: hook learned")
        assert(hook:GetSpecialValueInt("damage") == 150, "hook damage=" .. hook:GetSpecialValueInt("damage"))
        assert(hook:GetSpecialValueInt("hook_damage") == 0, "hook_damage alias must be 0, got " .. hook:GetSpecialValueInt("hook_damage"))
        assert(hook:GetSpecialValueInt("radius") == 0, "hook radius alias must be 0, got " .. hook:GetSpecialValueInt("radius"))
        assert(hook:GetSpecialValueInt("hook_width") == 100, "hook_width=" .. hook:GetSpecialValueInt("hook_width"))
        assert(hook:GetAbilityDamage() == 0, "hook GetAbilityDamage=" .. hook:GetAbilityDamage() .. " want=0")
        assert(hook:GetDuration() == 0, "hook GetDuration=" .. hook:GetDuration() .. " want=0")

        local heap = bot:GetAbilityByName("pudge_flesh_heap")
        assert(heap:GetLevel() >= 1, "setup: heap learned")
        assert(heap:GetSpecialValueFloat("duration") == 4, "heap sv duration=" .. heap:GetSpecialValueFloat("duration"))
        assert(heap:GetDuration() == 0, "heap GetDuration=" .. heap:GetDuration() .. " want=0")
        "#,
    );

    let drow = level_six_learned_all("npc_dota_hero_drow_ranger");
    run_workshop_on_session(
        &drow[0],
        "npc_dota_hero_drow_ranger",
        r#"
        local frost = bot:GetAbilityByName("drow_ranger_frost_arrows")
        assert(frost:GetLevel() >= 1, "setup: frost learned")
        assert(math.abs(frost:GetDuration() - 1.5) < 0.01, "frost GetDuration=" .. frost:GetDuration())
        assert(math.abs(frost:GetSpecialValueFloat("AbilityDuration") - 1.5) < 0.01, "frost AbilityDuration=" .. frost:GetSpecialValueFloat("AbilityDuration"))
        assert(frost:GetSpecialValueFloat("duration") == 0, "frost sv duration must be 0, got " .. frost:GetSpecialValueFloat("duration"))
        assert(frost:GetSpecialValueInt("damage") == 12, "frost sv damage=" .. frost:GetSpecialValueInt("damage"))
        assert(frost:GetAbilityDamage() == 0, "frost GetAbilityDamage=" .. frost:GetAbilityDamage() .. " want=0")
        "#,
    );

    // Unlearned ability GetDuration() must be 0 even when AbilityDuration exists in KV.
    assert_body_completes_as(
        "npc_dota_hero_abaddon",
        r#"
        local shield = bot:GetAbilityByName("abaddon_aphotic_shield")
        assert(shield:GetLevel() == 0, "setup: unlearned")
        assert(shield:GetDuration() == 0, "unlearned shield GetDuration=" .. shield:GetDuration() .. " want=0")
        "#,
    );

    // Lion Finger of Death overrides GetAbilityDamage() in Dota 7.42a (570 at lvl 1).
    let lion = level_six_learned_all("npc_dota_hero_lion");
    run_workshop_on_session(
        &lion[0],
        "npc_dota_hero_lion",
        r#"
        local finger = bot:GetAbilityByName("lion_finger_of_death")
        assert(finger:GetLevel() >= 1, "setup: finger learned")
        assert(finger:GetAbilityDamage() == 570, "finger GetAbilityDamage=" .. finger:GetAbilityDamage() .. " want=570")
        "#,
    );
}

// ============================================================================
// R9-6: Workshop GetAOERadius() parity (Shredder Chakram, Skewer, Mines, etc.)
// ============================================================================

#[test]
fn r9_6_workshop_get_aoe_radius_matches_dota_742a() {
    let shredder = level_six_learned_all("npc_dota_hero_shredder");
    run_workshop_on_session(
        &shredder[0],
        "npc_dota_hero_shredder",
        r#"
        local chakram = bot:GetAbilityByName("shredder_chakram")
        assert(chakram:GetAOERadius() == 200, "chakram GetAOERadius=" .. chakram:GetAOERadius() .. " want=200")
        "#,
    );

    let magnus = level_six_learned_all("npc_dota_hero_magnataur");
    run_workshop_on_session(
        &magnus[0],
        "npc_dota_hero_magnataur",
        r#"
        local skewer = bot:GetAbilityByName("magnataur_skewer")
        assert(skewer:GetAOERadius() == 800, "skewer GetAOERadius=" .. skewer:GetAOERadius() .. " want=800")
        "#,
    );

    let techies = level_six_learned_all("npc_dota_hero_techies");
    run_workshop_on_session(
        &techies[0],
        "npc_dota_hero_techies",
        r#"
        local mines = bot:GetAbilityByName("techies_land_mines")
        assert(mines:GetAOERadius() == 350, "mines GetAOERadius=" .. mines:GetAOERadius() .. " want=350")
        "#,
    );

    let axe = level_six_learned_all("npc_dota_hero_axe");
    run_workshop_on_session(
        &axe[0],
        "npc_dota_hero_axe",
        r#"
        local oma = bot:GetAbilityByName("axe_one_man_army")
        assert(oma:GetAOERadius() == 700, "axe_one_man_army GetAOERadius=" .. oma:GetAOERadius() .. " want=700")
        local cull = bot:GetAbilityByName("axe_culling_blade")
        assert(cull:GetAOERadius() == 0, "axe_culling_blade GetAOERadius=" .. cull:GetAOERadius() .. " want=0")
        "#,
    );

    assert_body_completes_as(
        "npc_dota_hero_bristleback",
        r#"
        local hb = bot:GetAbilityByName("bristleback_hairball")
        assert(hb:GetAOERadius() == 700, "bristleback_hairball lvl0 GetAOERadius=" .. hb:GetAOERadius() .. " want=700")
        "#,
    );
}

// ============================================================================
// R9-7: Final 127-hero sweep closure (GetCastRange lvl-0, GetCooldown, IsActivated)
// ============================================================================

#[test]
fn r9_7_workshop_cast_range_cooldown_and_is_activated_closure() {
    // lvl-0 GetCastRange() attack-range floor for tusk_walrus_punch, undying_bite, windrunner_focusfire.
    for (hero_key, ab_key, want) in [
        ("npc_dota_hero_tusk", "tusk_walrus_punch", 150),
        ("npc_dota_hero_undying", "undying_bite", 150),
        ("npc_dota_hero_windrunner", "windrunner_focusfire", 600),
    ] {
        assert_body_completes_as(
            hero_key,
            &format!(
                r#"
                local ab = bot:GetAbilityByName("{ab_key}")
                assert(ab ~= nil and ab:GetLevel() == 0, "setup: {ab_key} unlearned")
                assert(ab:GetCastRange() == {want}, "{ab_key} lvl0 cr=" .. ab:GetCastRange() .. " want={want}")
                "#
            ),
        );
    }

    // GetCooldown() evaluates AbilityCooldown with hero_levelup/scepter bonuses (axe_counter_helix 0.3,
    // chen_zealot 54 at lvl 6, treant_natures_guise 30 at lvl 6, invoker_invoke 6.1 with 1/1/1 orbs).
    let axe = level_six_learned_all("npc_dota_hero_axe");
    run_workshop_on_session(
        &axe[0],
        "npc_dota_hero_axe",
        r#"
        local helix = bot:GetAbilityByName("axe_counter_helix")
        assert(math.abs(helix:GetCooldown() - 0.3) < 0.02, "helix cd=" .. helix:GetCooldown() .. " want=0.3")
        "#,
    );

    let chen = level_six_learned_all("npc_dota_hero_chen");
    run_workshop_on_session(
        &chen[0],
        "npc_dota_hero_chen",
        r#"
        local zealot = bot:GetAbilityByName("chen_zealot")
        assert(math.abs(zealot:GetCooldown() - 54.0) < 0.05, "zealot cd=" .. zealot:GetCooldown() .. " want=54")
        "#,
    );

    let invoker = level_six_learned_all("npc_dota_hero_invoker");
    run_workshop_on_session(
        &invoker[0],
        "npc_dota_hero_invoker",
        r#"
        local inv = bot:GetAbilityByName("invoker_invoke")
        assert(math.abs(inv:GetCooldown() - 6.1) < 0.05, "invoke cd=" .. inv:GetCooldown() .. " want=6.1")
        "#,
    );

    // IsActivated(): visage_stone_form_self_cast == false at lvl 1 with no familiars.
    let visage = level_six_learned_all("npc_dota_hero_visage");
    run_workshop_on_session(
        &visage[0],
        "npc_dota_hero_visage",
        r#"
        local sf = bot:GetAbilityByName("visage_stone_form_self_cast")
        assert(sf ~= nil and sf:GetLevel() >= 1, "setup: visage_stone_form_self_cast learned")
        assert(sf:IsActivated() == false, "visage_stone_form_self_cast without familiars must be IsActivated=false")
        "#,
    );
}
