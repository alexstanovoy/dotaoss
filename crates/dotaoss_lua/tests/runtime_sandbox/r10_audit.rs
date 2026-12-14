//! Dota 7.42a (build 6997) conformance tests from the Round-10 Workshop bots closure audit.
use crate::{dota_conformance::workshop_team, support};
use dotaoss_client::IssuedOrder;
use dotaoss_lua::{BotSeat, LuaTeam, ModuleBank, SCRIPT_LIMITS};
use dotaoss_proto::{AbilitySlot, Cheat, HeroId, Order, SlotId, Target, Team, Vec2};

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
// R10-1: Dead allied hero and dead allied courier answer CanBeSeen() == true
// ============================================================================

#[test]
fn r10_1_dead_allied_hero_and_courier_can_be_seen_matches_dota_742a() {
    // Live Dota 7.42a (r10_probe): when an allied hero or allied courier dies, CanBeSeen()
    // remains true for both the dead bot itself and its living teammates (while IsAlive() is
    // false). Returning false broke OpenHyperAI's global_overrides.lua wrappers for
    // GetNearbyHeroes and GetLocation (391 DotaOSS-only crashes in r10-oha vs 0 in Dota 7.42a).
    let (mut local, mut sessions) = support::local_with_modifiers(
        &[
            (Team::Radiant, HeroId::LINA),
            (Team::Radiant, HeroId::AXE),
            (Team::Dire, HeroId::SVEN),
        ],
        Vec::new(),
    );
    let world = local.world_mut();
    world.cheats = true;
    world.cheat(SlotId(0), None, Cheat::StartGame, &mut Vec::new());
    world.cheat(
        SlotId(2),
        None,
        Cheat::Levels { count: 24 },
        &mut Vec::new(),
    );
    let lina = world.seats[0].unit.expect("radiant lina");
    let courier = world.seats[0].courier.expect("radiant courier");
    let sven = world.seats[2].unit.expect("dire sven");
    let mid = Vec2::from_ints(0, 0);
    world.transform.get_mut(sven).expect("sven pos").pos = mid;
    world.forget_walk(sven);
    world.transform.get_mut(courier).expect("courier pos").pos = mid + Vec2::from_ints(100, 0);
    world.forget_walk(courier);
    world.transform.get_mut(lina).expect("lina pos").pos = mid + Vec2::from_ints(120, 0);
    world.forget_walk(lina);
    world.settle();
    support::advance_sessions(&mut local, &mut sessions, 2);

    // Kill courier first, then kill Lina.
    let seen_courier = sessions[2]
        .current()
        .expect("dire view")
        .units
        .iter()
        .find(|u| u.kind == dotaoss_proto::UnitKind::Courier && u.owner == Some(SlotId(0)))
        .expect("courier visible to dire")
        .id;
    let attack_courier = IssuedOrder::hero(Order::Attack {
        target: Target::Unit(seen_courier),
    });
    support::step_issued(&mut local, &mut sessions, 2, &[attack_courier]);
    for _ in 0..300 {
        support::advance_sessions(&mut local, &mut sessions, 1);
        let courier_alive = sessions[0]
            .current()
            .expect("view")
            .units
            .iter()
            .any(|u| u.kind == dotaoss_proto::UnitKind::Courier && u.owner == Some(SlotId(0)));
        if !courier_alive {
            break;
        }
    }

    let seen_lina = sessions[2]
        .current()
        .expect("dire view")
        .units
        .iter()
        .find(|u| u.kind == dotaoss_proto::UnitKind::Hero && u.owner == Some(SlotId(0)))
        .expect("lina visible to dire")
        .id;
    let attack_lina = IssuedOrder::hero(Order::Attack {
        target: Target::Unit(seen_lina),
    });
    support::step_issued(&mut local, &mut sessions, 2, &[attack_lina]);
    for _ in 0..300 {
        support::advance_sessions(&mut local, &mut sessions, 1);
        if sessions[0].own_player().is_some_and(|p| p.respawn_left > 0) {
            break;
        }
    }
    assert!(
        sessions[0].own_player().is_some_and(|p| p.respawn_left > 0),
        "setup: radiant slot 0 hero must be dead"
    );

    let mut modules = ModuleBank::new(SCRIPT_LIMITS);
    modules.prepare_workshop();
    modules
        .insert(
            "bot_generic",
            br#"
            function Think()
                local bot = GetBot()
                local c0 = GetCourierForPlayer(0)
                assert(c0 ~= nil, "setup: courier 0 handle must exist")
                if bot:GetPlayerID() == 0 then
                    assert(not bot:IsAlive(), "setup: self must be dead")
                    assert(bot:CanBeSeen(), "dead self CanBeSeen() must be true")
                    assert(not c0:IsAlive(), "setup: courier 0 must be dead")
                    assert(c0:CanBeSeen(), "dead allied courier CanBeSeen() must be true")
                elseif bot:GetPlayerID() == 1 then
                    local ally0 = GetTeamMember(1)
                    assert(ally0 ~= nil and not ally0:IsAlive(), "setup: ally0 must be dead")
                    assert(ally0:CanBeSeen(), "dead allied hero CanBeSeen() must be true")
                    assert(not c0:IsAlive() and c0:CanBeSeen(), "teammate dead courier CanBeSeen() must be true")
                end
            end
            "#,
        )
        .expect("bot_generic");
    let seats = [
        BotSeat {
            slot: SlotId(0),
            hero: HeroId::LINA,
        },
        BotSeat {
            slot: SlotId(1),
            hero: HeroId::AXE,
        },
    ];
    let mut lua =
        LuaTeam::new(Team::Radiant, &seats, SCRIPT_LIMITS, support::DEFAULT_KEYS).expect("LuaTeam");
    lua.set_modules(modules).expect("modules");
    lua.load_pack().expect("pack");
    support::assert_ran_clean(&lua.think(&sessions[0]).expect("dead ally CanBeSeen think"));
}

// ============================================================================
// R10-2: Workshop GetManaCost() for Arcane Orb, Whirling Axes Melee, Hoof Stomp
// ============================================================================

#[test]
fn r10_2_workshop_mana_cost_arcane_orb_whirling_axes_melee_and_hoof_stomp() {
    // Live Dota 7.42a (r10_probe):
    // - obsidian_destroyer_arcane_orb: floor(current_mana * mana_cost_percentage / 100) (153 at 767 mp).
    // - troll_warlord_whirling_axes_melee (hidden in ranged stance): 50 from AbilityManaCost.
    // - centaur_hoof_stomp: GetManaCost() returns 0 at lvl 1 while GetSpecialValueInt("AbilityManaCost") == 100.
    let od = level_six_learned_all("npc_dota_hero_obsidian_destroyer");
    run_workshop_on_session(
        &od[0],
        "npc_dota_hero_obsidian_destroyer",
        r#"
        local orb = bot:GetAbilityByName("obsidian_destroyer_arcane_orb")
        assert(orb ~= nil and orb:GetLevel() == 1, "setup: arcane orb lvl 1")
        local want = math.floor(math.floor(bot:GetMana()) * 20 / 100)
        assert(want > 100, "setup: OD mana=" .. bot:GetMana())
        assert(orb:GetManaCost() == want,
            "arcane_orb GetManaCost()=" .. orb:GetManaCost() .. " want=" .. want)
        "#,
    );

    let troll = level_six_learned_all("npc_dota_hero_troll_warlord");
    run_workshop_on_session(
        &troll[0],
        "npc_dota_hero_troll_warlord",
        r#"
        local melee = bot:GetAbilityByName("troll_warlord_whirling_axes_melee")
        assert(melee ~= nil and melee:GetLevel() == 1, "setup: whirling axes melee lvl 1")
        assert(melee:GetManaCost() == 50,
            "whirling_axes_melee GetManaCost()=" .. melee:GetManaCost() .. " want=50")
        "#,
    );

    let centaur = level_six_learned_all("npc_dota_hero_centaur");
    run_workshop_on_session(
        &centaur[0],
        "npc_dota_hero_centaur",
        r#"
        local stomp = bot:GetAbilityByName("centaur_hoof_stomp")
        assert(stomp ~= nil and stomp:GetLevel() == 1, "setup: hoof stomp lvl 1")
        assert(stomp:GetManaCost() == 0,
            "centaur_hoof_stomp GetManaCost()=" .. stomp:GetManaCost() .. " want=0")
        assert(stomp:GetSpecialValueInt("AbilityManaCost") == 100,
            "centaur_hoof_stomp AbilityManaCost=" .. stomp:GetSpecialValueInt("AbilityManaCost"))
        "#,
    );
}

// ============================================================================
// R10-3: Workshop GetAOERadius() lvl-0 overrides, slot-0/1 formulas, and zeros
// ============================================================================

#[test]
fn r10_3_workshop_aoe_radius_lvl0_overrides_match_dota_742a() {
    // Live Dota 7.42a (r10_probe / 127-hero sweep A0):
    // muerta_gunslinger (lvl 0) == 575, tidehunter_anchor_smash (lvl 0) == 150,
    // visage_summon_familiars_stone_form (lvl 0) == 375.
    for (hero_key, ab_key, want) in [
        ("npc_dota_hero_muerta", "muerta_gunslinger", 575),
        ("npc_dota_hero_tidehunter", "tidehunter_anchor_smash", 150),
        (
            "npc_dota_hero_visage",
            "visage_summon_familiars_stone_form",
            375,
        ),
    ] {
        let (_local, sessions) = support::local_with_modifiers(
            &[(Team::Radiant, hero(hero_key)), (Team::Dire, HeroId::AXE)],
            Vec::new(),
        );
        let body = format!(
            r#"
            local ab = bot:GetAbilityByName("{ab_key}")
            assert(ab ~= nil and ab:GetLevel() == 0, "setup: {ab_key} lvl 0")
            assert(ab:GetAOERadius() == {want},
                "{ab_key} lvl0 GetAOERadius()=" .. ab:GetAOERadius() .. " want={want}")
            "#
        );
        run_workshop_on_session(&sessions[0], hero_key, &body);
    }
}

#[test]
fn r10_3_workshop_aoe_radius_slot01_formulas_match_dota_742a() {
    // Live Dota 7.42a (r10_probe / 127-hero sweep A1): exact non-zero GetAOERadius() formulas
    // for all 19 slot-0/1 abilities whose Dota C++ overrides differ from generic radius heuristics.
    let cases = [
        (
            "npc_dota_hero_dawnbreaker",
            "dawnbreaker_celestial_hammer",
            700,
        ),
        (
            "npc_dota_hero_dragon_knight",
            "dragon_knight_dragon_tail",
            90,
        ),
        (
            "npc_dota_hero_earthshaker",
            "earthshaker_enchant_totem",
            350,
        ),
        ("npc_dota_hero_grimstroke", "grimstroke_dark_artistry", 120),
        ("npc_dota_hero_gyrocopter", "gyrocopter_rocket_barrage", 400),
        ("npc_dota_hero_kez", "kez_echo_slash", 1000),
        ("npc_dota_hero_marci", "marci_companion_run", 450),
        ("npc_dota_hero_mars", "mars_spear", 900),
        ("npc_dota_hero_muerta", "muerta_the_calling", 580),
        ("npc_dota_hero_night_stalker", "night_stalker_void", 525),
        (
            "npc_dota_hero_phantom_lancer",
            "phantom_lancer_doppelwalk",
            325,
        ),
        ("npc_dota_hero_phoenix", "phoenix_icarus_dive", 1100),
        ("npc_dota_hero_primal_beast", "primal_beast_onslaught", 2000),
        ("npc_dota_hero_puck", "puck_illusory_orb", 1950),
        (
            "npc_dota_hero_rattletrap",
            "rattletrap_battery_assault",
            275,
        ),
        ("npc_dota_hero_slark", "slark_pounce", 700),
        (
            "npc_dota_hero_storm_spirit",
            "storm_spirit_static_remnant",
            235,
        ),
        ("npc_dota_hero_techies", "techies_sticky_bomb", 300),
        (
            "npc_dota_hero_void_spirit",
            "void_spirit_aether_remnant",
            300,
        ),
    ];
    for (hero_key, ab_key, want) in cases {
        let sessions = level_six_learned_all(hero_key);
        let body = format!(
            r#"
            local ab = bot:GetAbilityByName("{ab_key}")
            assert(ab ~= nil and ab:GetLevel() == 1, "setup: {ab_key} lvl 1")
            assert(ab:GetAOERadius() == {want},
                "{ab_key} lvl1 GetAOERadius()=" .. ab:GetAOERadius() .. " want={want}")
            "#
        );
        run_workshop_on_session(&sessions[0], hero_key, &body);
    }
}

#[test]
fn r10_3_workshop_aoe_radius_slot01_zero_overrides_match_dota_742a() {
    // Live Dota 7.42a (127-hero sweep A1): representative slot-0/1 abilities whose Dota C++
    // classes do not override GetAOERadius() and must return 0.
    let cases = [
        ("npc_dota_hero_abaddon", "abaddon_aphotic_shield"),
        ("npc_dota_hero_broodmother", "broodmother_insatiable_hunger"),
        ("npc_dota_hero_clinkz", "clinkz_strafe"),
        ("npc_dota_hero_earthshaker", "earthshaker_fissure"),
        ("npc_dota_hero_lina", "lina_dragon_slave"),
        ("npc_dota_hero_lion", "lion_impale"),
        ("npc_dota_hero_mars", "mars_gods_rebuke"),
        ("npc_dota_hero_rubick", "rubick_telekinesis"),
        ("npc_dota_hero_rubick", "rubick_fade_bolt"),
        ("npc_dota_hero_sand_king", "sandking_burrowstrike"),
        (
            "npc_dota_hero_skywrath_mage",
            "skywrath_mage_concussive_shot",
        ),
        ("npc_dota_hero_sven", "sven_great_cleave"),
        ("npc_dota_hero_tusk", "tusk_snowball"),
        ("npc_dota_hero_void_spirit", "void_spirit_dissimilate"),
        ("npc_dota_hero_zuus", "zuus_lightning_bolt"),
    ];
    for (hero_key, ab_key) in cases {
        let sessions = level_six_learned_all(hero_key);
        let body = format!(
            r#"
            local ab = bot:GetAbilityByName("{ab_key}")
            assert(ab ~= nil and ab:GetLevel() == 1, "setup: {ab_key} lvl 1")
            assert(ab:GetAOERadius() == 0,
                "{ab_key} lvl1 GetAOERadius()=" .. ab:GetAOERadius() .. " want=0")
            "#
        );
        run_workshop_on_session(&sessions[0], hero_key, &body);
    }
}

// ============================================================================
// R10-4: Innate AoE bonuses (Leshrac Defilement, Primal Beast Colossal, Rubick Curiosity)
// ============================================================================

#[test]
fn r10_4_innate_aoe_bonuses_leshrac_primal_beast_and_rubick() {
    // Live Dota 7.42a (r10_probe / 127-hero sweep A1):
    // - Leshrac lvl 6 (Defilement: +0.6 AoE per int, int=39.5 => +23.7):
    //   split_earth radius=173.7 (aoe=173), diabolic_edict radius=473.7 (aoe=473),
    //   lightning_storm radius=473.7 (aoe=0), pulse_nova radius=523.7 (aoe=523).
    // - Primal Beast lvl 6 (Colossal: +0.5% AoE per 100 max HP, hp=1140 => +5.5%):
    //   uproar radius=949.5 (aoe=0), trample aoe=210, pulverize aoe=606.
    // - Rubick lvl 6 (Curiosity: +2 AoE per hero level => +12):
    //   telekinesis radius=312.0 (aoe=0), fade_bolt radius=452.0 (aoe=0),
    //   telekinesis_land radius=312.0 (aoe=312).
    let leshrac = level_six_learned_all("npc_dota_hero_leshrac");
    run_workshop_on_session(
        &leshrac[0],
        "npc_dota_hero_leshrac",
        r#"
        local se = bot:GetAbilityByName("leshrac_split_earth")
        local de = bot:GetAbilityByName("leshrac_diabolic_edict")
        local ls = bot:GetAbilityByName("leshrac_lightning_storm")
        local pn = bot:GetAbilityByName("leshrac_pulse_nova")
        assert(math.abs(se:GetSpecialValueFloat("radius") - 173.7) < 0.01,
            "split_earth svr=" .. se:GetSpecialValueFloat("radius"))
        assert(se:GetAOERadius() == 173, "split_earth aoe=" .. se:GetAOERadius())
        assert(math.abs(de:GetSpecialValueFloat("radius") - 473.7) < 0.01,
            "diabolic_edict svr=" .. de:GetSpecialValueFloat("radius"))
        assert(de:GetAOERadius() == 473, "diabolic_edict aoe=" .. de:GetAOERadius())
        assert(math.abs(ls:GetSpecialValueFloat("radius") - 473.7) < 0.01,
            "lightning_storm svr=" .. ls:GetSpecialValueFloat("radius"))
        assert(ls:GetAOERadius() == 0, "lightning_storm aoe=" .. ls:GetAOERadius())
        assert(math.abs(pn:GetSpecialValueFloat("radius") - 523.7) < 0.01,
            "pulse_nova svr=" .. pn:GetSpecialValueFloat("radius"))
        assert(pn:GetAOERadius() == 523, "pulse_nova aoe=" .. pn:GetAOERadius())
        "#,
    );

    let pb = level_six_learned_all("npc_dota_hero_primal_beast");
    run_workshop_on_session(
        &pb[0],
        "npc_dota_hero_primal_beast",
        r#"
        local tr = bot:GetAbilityByName("primal_beast_trample")
        local up = bot:GetAbilityByName("primal_beast_uproar")
        local pv = bot:GetAbilityByName("primal_beast_pulverize")
        assert(math.abs(up:GetSpecialValueFloat("radius") - 949.5) < 0.01,
            "uproar svr=" .. up:GetSpecialValueFloat("radius"))
        assert(up:GetAOERadius() == 0, "uproar aoe=" .. up:GetAOERadius())
        assert(tr:GetAOERadius() == 210, "trample aoe=" .. tr:GetAOERadius())
        assert(pv:GetAOERadius() == 606, "pulverize aoe=" .. pv:GetAOERadius())
        "#,
    );

    let rubick = level_six_learned_all("npc_dota_hero_rubick");
    run_workshop_on_session(
        &rubick[0],
        "npc_dota_hero_rubick",
        r#"
        local tk = bot:GetAbilityByName("rubick_telekinesis")
        local fb = bot:GetAbilityByName("rubick_fade_bolt")
        local tl = bot:GetAbilityByName("rubick_telekinesis_land")
        assert(math.abs(tk:GetSpecialValueFloat("radius") - 312.0) < 0.01,
            "telekinesis svr=" .. tk:GetSpecialValueFloat("radius"))
        assert(tk:GetAOERadius() == 0, "telekinesis aoe=" .. tk:GetAOERadius())
        assert(math.abs(fb:GetSpecialValueFloat("radius") - 452.0) < 0.01,
            "fade_bolt svr=" .. fb:GetSpecialValueFloat("radius"))
        assert(fb:GetAOERadius() == 0, "fade_bolt aoe=" .. fb:GetAOERadius())
        assert(math.abs(tl:GetSpecialValueFloat("radius") - 312.0) < 0.01,
            "telekinesis_land svr=" .. tl:GetSpecialValueFloat("radius"))
        assert(tl:GetAOERadius() == 312, "telekinesis_land aoe=" .. tl:GetAOERadius())
        "#,
    );
}
