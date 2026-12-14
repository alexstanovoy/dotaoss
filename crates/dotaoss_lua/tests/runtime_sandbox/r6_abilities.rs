//! Dota 7.42a (build 6997) conformance tests from the Round-6 Workshop bots audit.
use crate::{
    dota_conformance::{assert_body_completes_as, workshop_team},
    support,
};
use dotaoss_client::IssuedOrder;
use dotaoss_proto::{
    AbilityId, AbilitySlot, Cheat, HeroId, ItemId, ModifierSpec, Order, SlotId, Target, Team, Vec2,
};

#[test]
fn can_ability_be_upgraded_does_not_require_an_unspent_ability_point() {
    // Dota 7.42a (round-6 127-hero sweep, points == 0): after spending the level-1 point on
    // slot 0, every other learnable level-1 ability still answers CanAbilityBeUpgraded() == true
    // (331 eligible slots across all 127 heroes; DotaOSS returns 0 because it gates on ability_points > 0).
    let (mut local, mut sessions) = support::local_with_modifiers(
        &[(Team::Radiant, HeroId::SVEN), (Team::Dire, HeroId::AXE)],
        Vec::new(),
    );
    let learn = crate::support::issue(
        &mut sessions[0],
        IssuedOrder::hero(Order::Learn {
            slot: AbilitySlot(0),
        }),
    );
    support::step_accepted(&mut local, &mut sessions, &[&[learn], &[]]);
    support::advance_sessions(&mut local, &mut sessions, 2);

    let mut lua = workshop_team(
        Team::Radiant,
        SlotId(0),
        HeroId::SVEN,
        "function Think()
            local bot = GetBot()
            assert(bot:GetAbilityPoints() == 0, 'points=' .. bot:GetAbilityPoints())
            local q = bot:GetAbilityByName('sven_storm_bolt')
            local w = bot:GetAbilityByName('sven_great_cleave')
            local e = bot:GetAbilityByName('sven_warcry')
            local r = bot:GetAbilityByName('sven_gods_strength')
            assert(q:GetLevel() == 1 and not q:CanAbilityBeUpgraded(), 'q needs hero lvl 3')
            assert(not r:CanAbilityBeUpgraded(), 'r needs hero lvl 6')
            assert(w:CanAbilityBeUpgraded(), 'sven_great_cleave must stay upgradable at 0 points')
            assert(e:CanAbilityBeUpgraded(), 'sven_warcry must stay upgradable at 0 points')
         end",
    );
    support::assert_ran_clean(&lua.think(&sessions[0]).expect("think"));
}

#[test]
fn can_ability_be_upgraded_stays_true_while_the_hero_is_dead() {
    // Dota 7.42a (round-6 probe): while dead with unspent points, eligible abilities, talents,
    // and Attribute Bonus still answer CanAbilityBeUpgraded() == true, and ActionImmediate_LevelAbility
    // succeeds while dead. DotaOSS gates CanAbilityBeUpgraded() on `alive`.
    let (mut local, mut sessions) = support::local_with_modifiers(
        &[(Team::Radiant, HeroId::SVEN), (Team::Dire, HeroId::AXE)],
        Vec::new(),
    );
    local.world_mut().cheats = true;
    let dire_fountain =
        dotaoss_core::fountain_pos(local.world().map, Team::Dire) + Vec2::from_ints(-400, -400);
    let lvls = crate::support::issue(
        &mut sessions[0],
        IssuedOrder::hero(Order::Cheat {
            cheat: Cheat::Levels { count: 9 },
        }),
    );
    let tp0 = crate::support::issue(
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
    support::step_accepted(&mut local, &mut sessions, &[&[lvls, tp0, frail], &[]]);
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
    assert!(
        sessions[0]
            .current()
            .expect("view")
            .player(SlotId(0))
            .is_some_and(|p| p.respawn_left > 0),
        "Sven must be dead before checking dead CanAbilityBeUpgraded"
    );

    let mut lua = workshop_team(
        Team::Radiant,
        SlotId(0),
        HeroId::SVEN,
        "function Think()
            local bot = GetBot()
            assert(not bot:IsAlive(), 'hero must be dead')
            local q = bot:GetAbilityByName('sven_storm_bolt')
            local attr = bot:GetAbilityByName('special_bonus_attributes')
            assert(q:CanAbilityBeUpgraded(), 'sven_storm_bolt must be upgradable while dead')
            assert(attr:CanAbilityBeUpgraded(), 'special_bonus_attributes must be upgradable while dead')
            bot:ActionImmediate_LevelAbility('sven_storm_bolt')
         end",
    );
    support::assert_ran_clean(&lua.think(&sessions[0]).expect("think"));
}

#[test]
fn can_ability_be_upgraded_matches_dota_on_all_nine_level_one_companion_slots() {
    // Dota 7.42a (round-6 127-hero sweep, level 1 with 1 ability point): exact CanAbilityBeUpgraded()
    // answers for all nine companion/sub-ability slots where DotaOSS disagrees with Dota across the 127 heroes.
    let cases: &[(&str, &str, bool)] = &[
        (
            "npc_dota_hero_alchemist",
            "alchemist_unstable_concoction_throw",
            true,
        ),
        ("npc_dota_hero_bane", "bane_nightmare_end", true),
        ("npc_dota_hero_dawnbreaker", "dawnbreaker_land", true),
        ("npc_dota_hero_kunkka", "kunkka_return", true),
        ("npc_dota_hero_wisp", "wisp_spirits_in", true),
        ("npc_dota_hero_wisp", "wisp_spirits_out", true),
        (
            "npc_dota_hero_elder_titan",
            "elder_titan_move_spirit",
            false,
        ),
        ("npc_dota_hero_puck", "puck_ethereal_jaunt", false),
        (
            "npc_dota_hero_shadow_demon",
            "shadow_demon_shadow_poison_release",
            false,
        ),
    ];
    for &(hero, ability, want) in cases {
        assert_body_completes_as(
            hero,
            &format!(
                "local ab = bot:GetAbilityByName('{ability}')
                 assert(ab ~= nil, '{hero} missing {ability}')
                 assert(ab:CanAbilityBeUpgraded() == {want}, '{hero} {ability} CanAbilityBeUpgraded=' .. tostring(ab:CanAbilityBeUpgraded()) .. ' want={want}')"
            ),
        );
    }
}

#[test]
fn fourteen_opening_companions_and_hidden_innates_answer_is_hidden_true() {
    // Dota 7.42a (round-6 127-hero sweep, level 1): 11 inactive sub-abilities lacking BarRule and
    // 3 hidden innates whose AbilityDef.hidden is false all answer IsHidden() == true in Dota.
    let cases: &[(&str, &str)] = &[
        (
            "npc_dota_hero_ancient_apparition",
            "ancient_apparition_ice_blast_release",
        ),
        ("npc_dota_hero_bane", "bane_nightmare_end"),
        ("npc_dota_hero_dawnbreaker", "dawnbreaker_converge"),
        ("npc_dota_hero_dawnbreaker", "dawnbreaker_land"),
        ("npc_dota_hero_elder_titan", "elder_titan_move_spirit"),
        ("npc_dota_hero_kunkka", "kunkka_return"),
        ("npc_dota_hero_life_stealer", "life_stealer_consume"),
        (
            "npc_dota_hero_primal_beast",
            "primal_beast_onslaught_release",
        ),
        ("npc_dota_hero_tusk", "tusk_launch_snowball"),
        ("npc_dota_hero_wisp", "wisp_spirits_in"),
        ("npc_dota_hero_wisp", "wisp_spirits_out"),
        ("npc_dota_hero_hoodwink", "hoodwink_mistwoods_wayfarer"),
        ("npc_dota_hero_spirit_breaker", "spirit_breaker_bull_rush"),
        ("npc_dota_hero_tiny", "tiny_insurmountable"),
    ];
    for &(hero, ability) in cases {
        assert_body_completes_as(
            hero,
            &format!(
                "local ab = bot:GetAbilityByName('{ability}')
                 assert(ab ~= nil, '{hero} missing {ability}')
                 assert(ab:IsHidden() == true, '{hero} {ability} IsHidden=' .. tostring(ab:IsHidden()) .. ' want=true')"
            ),
        );
    }
}

#[test]
fn crystal_maiden_freezing_field_without_scepter_does_not_unhide_stop() {
    // Dota 7.42a (round-6 probes): without Aghanim's Scepter, channeling Freezing Field keeps
    // crystal_maiden_freezing_field IsHidden() == false and crystal_maiden_freezing_field_stop
    // IsHidden() == true; the swap only occurs with Aghanim's Scepter.
    let (mut local, mut sessions) = support::local_with_modifiers(
        &[
            (Team::Radiant, HeroId::CRYSTAL_MAIDEN),
            (Team::Dire, HeroId::AXE),
        ],
        Vec::new(),
    );
    local.world_mut().cheats = true;
    let lvl = crate::support::issue(
        &mut sessions[0],
        IssuedOrder::hero(Order::Cheat {
            cheat: Cheat::Levels { count: 10 },
        }),
    );
    let max = crate::support::issue(
        &mut sessions[0],
        IssuedOrder::hero(Order::Cheat {
            cheat: Cheat::MaxAbilities,
        }),
    );
    support::step_accepted(&mut local, &mut sessions, &[&[lvl, max], &[]]);
    support::advance_sessions(&mut local, &mut sessions, 2);

    let ff_slot = sessions[0]
        .current()
        .expect("view")
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::CRYSTAL_MAIDEN))
        .expect("cm")
        .abilities
        .iter()
        .position(|a| a.id == AbilityId::FREEZING_FIELD)
        .expect("ff slot") as u8;
    let cast = crate::support::issue(
        &mut sessions[0],
        IssuedOrder::hero(Order::Cast {
            slot: AbilitySlot(ff_slot),
            target: Target::None,
        }),
    );
    support::step_accepted(&mut local, &mut sessions, &[&[cast], &[]]);
    support::advance_sessions(&mut local, &mut sessions, 5);

    let mut lua = workshop_team(
        Team::Radiant,
        SlotId(0),
        HeroId::CRYSTAL_MAIDEN,
        "function Think()
            local bot = GetBot()
            assert(bot:IsChanneling() and not bot:HasScepter(), 'channelling without scepter')
            local ff = bot:GetAbilityByName('crystal_maiden_freezing_field')
            local stop = bot:GetAbilityByName('crystal_maiden_freezing_field_stop')
            assert(not ff:IsHidden(), 'freezing_field must stay visible without scepter')
            assert(stop:IsHidden(), 'freezing_field_stop must stay hidden without scepter')
         end",
    );
    support::assert_ran_clean(&lua.think(&sessions[0]).expect("think"));
}

#[test]
fn chaos_knight_armageddon_windup_keeps_flank_end_hidden_until_charge() {
    // Dota 7.42a (round-6 probe): during Armageddon's 1.3 s windup before the charge begins,
    // chaos_knight_armageddon stays IsHidden() == false and chaos_knight_armageddons_flank_end stays true.
    let (mut local, mut sessions) = support::local_with_modifiers(
        &[
            (Team::Radiant, HeroId::CHAOS_KNIGHT),
            (Team::Dire, HeroId::AXE),
        ],
        Vec::new(),
    );
    local.world_mut().cheats = true;
    let at = support::OPEN_MID;
    let setup = [
        IssuedOrder::hero(Order::Cheat {
            cheat: Cheat::Levels { count: 10 },
        }),
        IssuedOrder::hero(Order::Cheat {
            cheat: Cheat::MaxAbilities,
        }),
        IssuedOrder::hero(Order::Cheat {
            cheat: Cheat::Teleport { at },
        }),
    ];
    let issued: Vec<_> = setup
        .into_iter()
        .map(|o| crate::support::issue(&mut sessions[0], o))
        .collect();
    support::step_accepted(&mut local, &mut sessions, &[&issued, &[]]);
    support::advance_sessions(&mut local, &mut sessions, 2);

    let ph_slot = sessions[0]
        .own_hero()
        .expect("ck")
        .abilities
        .iter()
        .position(|a| a.id == AbilityId::PHANTASM)
        .expect("phantasm") as u8;
    let cast_ph = crate::support::issue(
        &mut sessions[0],
        IssuedOrder::hero(Order::Cast {
            slot: AbilitySlot(ph_slot),
            target: Target::None,
        }),
    );
    support::step_accepted(&mut local, &mut sessions, &[&[cast_ph], &[]]);
    support::advance_sessions(&mut local, &mut sessions, 30);

    let arm_slot = sessions[0]
        .own_hero()
        .expect("ck")
        .abilities
        .iter()
        .position(|a| a.id == AbilityId::ARMAGEDDON)
        .expect("armageddon") as u8;
    let cast_arm = crate::support::issue(
        &mut sessions[0],
        IssuedOrder::hero(Order::Cast {
            slot: AbilitySlot(arm_slot),
            target: Target::Pos(at + Vec2::from_ints(800, 0)),
        }),
    );
    support::step_accepted(&mut local, &mut sessions, &[&[cast_arm], &[]]);
    for _ in 0..45 {
        support::advance_sessions(&mut local, &mut sessions, 1);
        if sessions[0]
            .own_hero()
            .expect("ck")
            .effects
            .iter()
            .any(|e| e.id == dotaoss_proto::EffectId::ARMAGEDDON_WINDUP)
        {
            break;
        }
    }
    assert!(
        sessions[0]
            .own_hero()
            .expect("ck")
            .effects
            .iter()
            .any(|e| e.id == dotaoss_proto::EffectId::ARMAGEDDON_WINDUP),
        "Armageddon windup effect must be active"
    );

    let mut lua = workshop_team(
        Team::Radiant,
        SlotId(0),
        HeroId::CHAOS_KNIGHT,
        "function Think()
            local bot = GetBot()
            local arm = bot:GetAbilityByName('chaos_knight_armageddon')
            local stop = bot:GetAbilityByName('chaos_knight_armageddons_flank_end')
            assert(not arm:IsHidden(), 'armageddon stays visible during windup')
            assert(stop:IsHidden(), 'armageddons_flank_end stays hidden during windup')
         end",
    );
    support::assert_ran_clean(&lua.think(&sessions[0]).expect("think"));
}

#[test]
fn windranger_focusfire_cancel_stays_hidden_during_focusfire() {
    // Dota 7.42a (round-6 probe): while Focus Fire is active on a target,
    // windrunner_focusfire_cancel stays IsHidden() == true.
    let (mut local, mut sessions) = support::local_with_modifiers(
        &[
            (Team::Radiant, HeroId::WINDRUNNER),
            (Team::Dire, HeroId::AXE),
        ],
        Vec::new(),
    );
    local.world_mut().cheats = true;
    let at = support::OPEN_MID;
    let r_orders: Vec<_> = [
        IssuedOrder::hero(Order::Cheat {
            cheat: Cheat::Levels { count: 10 },
        }),
        IssuedOrder::hero(Order::Cheat {
            cheat: Cheat::MaxAbilities,
        }),
        IssuedOrder::hero(Order::Cheat {
            cheat: Cheat::Teleport { at },
        }),
    ]
    .into_iter()
    .map(|o| crate::support::issue(&mut sessions[0], o))
    .collect();
    let d_tp = crate::support::issue(
        &mut sessions[1],
        IssuedOrder::hero(Order::Cheat {
            cheat: Cheat::Teleport {
                at: at + Vec2::from_ints(350, 0),
            },
        }),
    );
    support::step_accepted(&mut local, &mut sessions, &[&r_orders, &[d_tp]]);
    support::advance_sessions(&mut local, &mut sessions, 2);

    let axe_id = sessions[0]
        .current()
        .expect("view")
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::AXE))
        .expect("axe visible")
        .id;
    let ff_slot = sessions[0]
        .own_hero()
        .expect("wr")
        .abilities
        .iter()
        .position(|a| a.id == AbilityId::FOCUSFIRE)
        .expect("focusfire") as u8;
    let cast_ff = crate::support::issue(
        &mut sessions[0],
        IssuedOrder::hero(Order::Cast {
            slot: AbilitySlot(ff_slot),
            target: Target::Unit(axe_id),
        }),
    );
    support::step_accepted(&mut local, &mut sessions, &[&[cast_ff], &[]]);
    support::advance_sessions(&mut local, &mut sessions, 10);

    let mut lua = workshop_team(
        Team::Radiant,
        SlotId(0),
        HeroId::WINDRUNNER,
        "function Think()
            local bot = GetBot()
            assert(bot:HasModifier('modifier_windrunner_focusfire'), 'focusfire active')
            local cancel = bot:GetAbilityByName('windrunner_focusfire_cancel')
            assert(cancel:IsHidden(), 'windrunner_focusfire_cancel stays hidden during Focus Fire')
         end",
    );
    support::assert_ran_clean(&lua.think(&sessions[0]).expect("think"));
}

#[test]
fn get_behavior_hidden_bit_stays_static_when_is_hidden_flips_dynamically() {
    // Dota 7.42a (round-6 probe): GetBehavior() returns the static script behavior mask and does
    // not toggle bit 0 (ABILITY_BEHAVIOR_HIDDEN) when IsHidden() flips dynamically during brew.
    let (mut local, mut sessions) = support::local_with_modifiers(
        &[
            (Team::Radiant, HeroId::ALCHEMIST),
            (Team::Dire, HeroId::AXE),
        ],
        Vec::new(),
    );
    let learn = crate::support::issue(
        &mut sessions[0],
        IssuedOrder::hero(Order::Learn {
            slot: AbilitySlot(1),
        }),
    );
    support::step_accepted(&mut local, &mut sessions, &[&[learn], &[]]);
    support::advance_sessions(&mut local, &mut sessions, 2);

    let cast = crate::support::issue(
        &mut sessions[0],
        IssuedOrder::hero(Order::Cast {
            slot: AbilitySlot(1),
            target: Target::None,
        }),
    );
    support::step_accepted(&mut local, &mut sessions, &[&[cast], &[]]);
    support::advance_sessions(&mut local, &mut sessions, 4);

    let mut lua = workshop_team(
        Team::Radiant,
        SlotId(0),
        HeroId::ALCHEMIST,
        "function Think()
            local bot = GetBot()
            local brew = bot:GetAbilityByName('alchemist_unstable_concoction')
            local throw = bot:GetAbilityByName('alchemist_unstable_concoction_throw')
            assert(brew:IsHidden() and not throw:IsHidden(), 'brew swapped during brew')
            assert(math.floor(brew:GetBehavior()) % 2 == 0, 'brew GetBehavior must not gain HIDDEN bit: ' .. brew:GetBehavior())
            assert(math.floor(throw:GetBehavior()) % 2 == 1, 'throw GetBehavior must keep static HIDDEN bit: ' .. throw:GetBehavior())
         end",
    );
    support::assert_ran_clean(&lua.think(&sessions[0]).expect("think"));
}

#[test]
fn is_activated_is_true_for_hidden_abilities_and_false_for_idle_trigger_gated_abilities() {
    // Dota 7.42a (round-6 127-hero sweep, 1940 slots): IsActivated() is independent of IsHidden().
    // Hidden innates, hidden Scepter/Shard abilities, and Attribute Bonus all answer true; only the
    // ten idle trigger-gated abilities below answer false at level 1.
    assert_body_completes_as(
        "npc_dota_hero_lina",
        "for _, name in ipairs({'lina_flame_cloak', 'lina_slow_burn', 'special_bonus_attributes'}) do
            local ab = bot:GetAbilityByName(name)
            assert(ab ~= nil and ab:IsHidden(), name .. ' must be hidden')
            assert(ab:IsActivated() == true, name .. ' IsActivated=' .. tostring(ab:IsActivated()) .. ' want=true')
         end",
    );

    let inactive_at_spawn: &[(&str, &str)] = &[
        ("npc_dota_hero_chaos_knight", "chaos_knight_armageddon"),
        ("npc_dota_hero_chen", "chen_zealot"),
        ("npc_dota_hero_dazzle", "dazzle_through_the_realm"),
        ("npc_dota_hero_monkey_king", "monkey_king_primal_spring"),
        (
            "npc_dota_hero_monkey_king",
            "monkey_king_primal_spring_early",
        ),
        ("npc_dota_hero_monkey_king", "monkey_king_transfiguration"),
        ("npc_dota_hero_phoenix", "phoenix_sun_ray_toggle_move"),
        ("npc_dota_hero_puck", "puck_ethereal_jaunt"),
        ("npc_dota_hero_snapfire", "snapfire_spit_creep"),
        ("npc_dota_hero_tusk", "tusk_launch_snowball"),
    ];
    for &(hero, ability) in inactive_at_spawn {
        assert_body_completes_as(
            hero,
            &format!(
                "local ab = bot:GetAbilityByName('{ability}')
                 assert(ab ~= nil, '{hero} missing {ability}')
                 assert(ab:IsActivated() == false, '{hero} {ability} IsActivated=' .. tostring(ab:IsActivated()) .. ' want=false')"
            ),
        );
    }
}

#[test]
fn puck_ethereal_jaunt_flips_is_activated_while_illusory_orb_is_in_flight() {
    // Dota 7.42a (round-6 probe): puck_ethereal_jaunt stays IsHidden() == false throughout, while
    // IsActivated() flips false -> true during Illusory Orb flight -> false after the orb ends.
    let (mut local, mut sessions) = support::local_with_modifiers(
        &[(Team::Radiant, HeroId::PUCK), (Team::Dire, HeroId::AXE)],
        Vec::new(),
    );
    local.world_mut().cheats = true;
    let at = support::OPEN_MID;
    let setup: Vec<_> = [
        IssuedOrder::hero(Order::Learn {
            slot: AbilitySlot(0),
        }),
        IssuedOrder::hero(Order::Cheat {
            cheat: Cheat::Teleport { at },
        }),
    ]
    .into_iter()
    .map(|o| crate::support::issue(&mut sessions[0], o))
    .collect();
    support::step_accepted(&mut local, &mut sessions, &[&setup, &[]]);
    support::advance_sessions(&mut local, &mut sessions, 2);

    let check = |sessions: &[dotaoss_client::ClientSession], want_act: bool, label: &str| {
        let mut lua = workshop_team(
            Team::Radiant,
            SlotId(0),
            HeroId::PUCK,
            &format!(
                "function Think()
                    local j = GetBot():GetAbilityByName('puck_ethereal_jaunt')
                    assert(j ~= nil and not j:IsHidden(), 'jaunt stays visible {label}')
                    assert(j:IsActivated() == {want_act}, 'jaunt IsActivated {label}=' .. tostring(j:IsActivated()) .. ' want={want_act}')
                 end"
            ),
        );
        support::assert_ran_clean(&lua.think(&sessions[0]).expect("think"));
    };

    check(&sessions, false, "before_orb");

    let cast_orb = crate::support::issue(
        &mut sessions[0],
        IssuedOrder::hero(Order::Cast {
            slot: AbilitySlot(0),
            target: Target::Pos(at + Vec2::from_ints(1200, 0)),
        }),
    );
    support::step_accepted(&mut local, &mut sessions, &[&[cast_orb], &[]]);
    support::advance_sessions(&mut local, &mut sessions, 12);
    check(&sessions, true, "during_orb");

    support::advance_sessions(&mut local, &mut sessions, 120);
    check(&sessions, false, "after_orb");
}

#[test]
fn kez_stance_switch_swaps_katana_and_sai_ability_slots() {
    // Dota 7.42a (round-6 probe): switching Kez from Katana to Sai swaps GetAbilityInSlot
    // indices 0, 1, 2, 5 <-> 6, 7, 8, 9 (DotaOSS always walks static script_slots).
    let (mut local, mut sessions) = support::local_with_modifiers(
        &[(Team::Radiant, HeroId::KEZ), (Team::Dire, HeroId::AXE)],
        Vec::new(),
    );
    support::advance_sessions(&mut local, &mut sessions, 2);

    let switch_slot = sessions[0]
        .own_hero()
        .expect("kez")
        .abilities
        .iter()
        .position(|a| a.id == AbilityId::SWITCH_DISCIPLINE)
        .expect("switch discipline") as u8;
    let cast = crate::support::issue(
        &mut sessions[0],
        IssuedOrder::hero(Order::Cast {
            slot: AbilitySlot(switch_slot),
            target: Target::None,
        }),
    );
    support::step_accepted(&mut local, &mut sessions, &[&[cast], &[]]);
    support::advance_sessions(&mut local, &mut sessions, 3);

    let mut lua = workshop_team(
        Team::Radiant,
        SlotId(0),
        HeroId::KEZ,
        "function Think()
            local bot = GetBot()
            local want = {
                [0] = 'kez_falcon_rush',
                [1] = 'kez_talon_toss',
                [2] = 'kez_shodo_sai',
                [5] = 'kez_ravens_veil',
                [6] = 'kez_echo_slash',
                [7] = 'kez_grappling_claw',
                [8] = 'kez_kazurai_katana',
                [9] = 'kez_raptor_dance',
            }
            for slot, name in pairs(want) do
                local a = bot:GetAbilityInSlot(slot)
                local got = a and a:GetName() or 'nil'
                assert(got == name, 'sai slot ' .. slot .. ' got ' .. got .. ' want ' .. name)
            end
         end",
    );
    support::assert_ran_clean(&lua.think(&sessions[0]).expect("think"));
}

#[test]
fn invoker_invoked_spell_occupies_slot_three() {
    // Dota 7.42a (round-6 probe): invoking Cold Snap places invoker_cold_snap in GetAbilityInSlot(3)
    // (DotaOSS keeps invoker_empty1 in slot 3 because it walks static script_slots).
    let (mut local, mut sessions) = support::local_with_modifiers(
        &[(Team::Radiant, HeroId::INVOKER), (Team::Dire, HeroId::AXE)],
        Vec::new(),
    );
    local.world_mut().cheats = true;
    let setup: Vec<_> = [
        IssuedOrder::hero(Order::Cheat {
            cheat: Cheat::Levels { count: 5 },
        }),
        IssuedOrder::hero(Order::Learn {
            slot: AbilitySlot(0),
        }),
    ]
    .into_iter()
    .map(|o| crate::support::issue(&mut sessions[0], o))
    .collect();
    support::step_accepted(&mut local, &mut sessions, &[&setup, &[]]);
    support::advance_sessions(&mut local, &mut sessions, 2);

    let invoke_slot = sessions[0]
        .own_hero()
        .expect("invoker")
        .abilities
        .iter()
        .position(|a| a.id == AbilityId::INVOKE)
        .expect("invoke slot") as u8;
    for _ in 0..3 {
        let q = crate::support::issue(
            &mut sessions[0],
            IssuedOrder::hero(Order::Cast {
                slot: AbilitySlot(0),
                target: Target::None,
            }),
        );
        support::step_accepted(&mut local, &mut sessions, &[&[q], &[]]);
    }
    let inv = crate::support::issue(
        &mut sessions[0],
        IssuedOrder::hero(Order::Cast {
            slot: AbilitySlot(invoke_slot),
            target: Target::None,
        }),
    );
    support::step_accepted(&mut local, &mut sessions, &[&[inv], &[]]);
    support::advance_sessions(&mut local, &mut sessions, 3);

    let mut lua = workshop_team(
        Team::Radiant,
        SlotId(0),
        HeroId::INVOKER,
        "function Think()
            local bot = GetBot()
            local s3 = bot:GetAbilityInSlot(3)
            local got = s3 and s3:GetName() or 'nil'
            assert(got == 'invoker_cold_snap', 'invoker slot 3 got ' .. got .. ' want invoker_cold_snap')
            assert(not s3:IsHidden(), 'invoked slot 3 must be visible')
         end",
    );
    support::assert_ran_clean(&lua.think(&sessions[0]).expect("think"));
}

#[test]
fn rubick_stolen_spell_occupies_slot_three_and_answers_is_stolen_true() {
    // Dota 7.42a (round-6 probe): after Rubick steals alchemist_acid_spray, GetAbilityInSlot(3)
    // returns alchemist_acid_spray (IsHidden() == false) and IsStolen() answers true.
    let (mut local, mut sessions) = support::local_with_modifiers(
        &[
            (Team::Radiant, HeroId::RUBICK),
            (Team::Dire, HeroId::ALCHEMIST),
        ],
        Vec::new(),
    );
    local.world_mut().cheats = true;
    let at = support::OPEN_MID;
    let r_setup: Vec<_> = [
        IssuedOrder::hero(Order::Cheat {
            cheat: Cheat::Levels { count: 6 },
        }),
        IssuedOrder::hero(Order::Cheat {
            cheat: Cheat::MaxAbilities,
        }),
        IssuedOrder::hero(Order::Cheat {
            cheat: Cheat::Teleport { at },
        }),
    ]
    .into_iter()
    .map(|o| crate::support::issue(&mut sessions[0], o))
    .collect();
    let d_setup: Vec<_> = [
        IssuedOrder::hero(Order::Cheat {
            cheat: Cheat::Levels { count: 2 },
        }),
        IssuedOrder::hero(Order::Cheat {
            cheat: Cheat::MaxAbilities,
        }),
        IssuedOrder::hero(Order::Cheat {
            cheat: Cheat::Teleport {
                at: at + Vec2::from_ints(350, 0),
            },
        }),
    ]
    .into_iter()
    .map(|o| crate::support::issue(&mut sessions[1], o))
    .collect();
    support::step_accepted(&mut local, &mut sessions, &[&r_setup, &d_setup]);
    support::advance_sessions(&mut local, &mut sessions, 2);

    let spray = crate::support::issue(
        &mut sessions[1],
        IssuedOrder::hero(Order::Cast {
            slot: AbilitySlot(0),
            target: Target::Pos(at + Vec2::from_ints(200, 0)),
        }),
    );
    support::step_accepted(&mut local, &mut sessions, &[&[], &[spray]]);
    support::advance_sessions(&mut local, &mut sessions, 15);

    let alch_id = sessions[0]
        .current()
        .expect("view")
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::ALCHEMIST))
        .expect("alch visible")
        .id;
    let steal_slot = sessions[0]
        .own_hero()
        .expect("rubick")
        .abilities
        .iter()
        .position(|a| a.id == AbilityId::SPELL_STEAL)
        .expect("spell steal") as u8;
    let steal = crate::support::issue(
        &mut sessions[0],
        IssuedOrder::hero(Order::Cast {
            slot: AbilitySlot(steal_slot),
            target: Target::Unit(alch_id),
        }),
    );
    support::step_accepted(&mut local, &mut sessions, &[&[steal], &[]]);
    support::advance_sessions(&mut local, &mut sessions, 30);

    let mut lua = workshop_team(
        Team::Radiant,
        SlotId(0),
        HeroId::RUBICK,
        "function Think()
            local bot = GetBot()
            local by_name = bot:GetAbilityByName('alchemist_acid_spray')
            assert(by_name ~= nil, 'stolen acid_spray must be accessible by name')
            assert(by_name:IsStolen() == true, 'stolen spell must answer IsStolen() == true')
            local s3 = bot:GetAbilityInSlot(3)
            local got = s3 and s3:GetName() or 'nil'
            assert(got == 'alchemist_acid_spray', 'rubick slot 3 got ' .. got .. ' want alchemist_acid_spray')
         end",
    );
    support::assert_ran_clean(&lua.think(&sessions[0]).expect("think"));
}

#[test]
fn learning_boundless_strike_keeps_monkey_king_mischief_at_level_one() {
    // Dota 7.42a (round-6 127-hero sweep): Monkey King's innate monkey_king_mischief starts at
    // level 1 and stays level 1 after learning monkey_king_boundless_strike. In DotaOSS,
    // AbilityBook::sync_linked_levels() overwrites MISCHIEF.level to WUKONGS_COMMAND.level (0)
    // via draft_bundle(WUKONGS_COMMAND).
    let (mut local, mut sessions) = support::local_with_modifiers(
        &[
            (Team::Radiant, HeroId::MONKEY_KING),
            (Team::Dire, HeroId::AXE),
        ],
        Vec::new(),
    );
    let learn = crate::support::issue(
        &mut sessions[0],
        IssuedOrder::hero(Order::Learn {
            slot: AbilitySlot(0),
        }),
    );
    support::step_accepted(&mut local, &mut sessions, &[&[learn], &[]]);
    support::advance_sessions(&mut local, &mut sessions, 2);

    let mut lua = workshop_team(
        Team::Radiant,
        SlotId(0),
        HeroId::MONKEY_KING,
        "function Think()
            local bot = GetBot()
            local q = bot:GetAbilityByName('monkey_king_boundless_strike')
            local m = bot:GetAbilityByName('monkey_king_mischief')
            assert(q:GetLevel() == 1, 'boundless strike learned')
            assert(m:GetLevel() == 1, 'monkey_king_mischief must stay level 1, got ' .. m:GetLevel())
         end",
    );
    support::assert_ran_clean(&lua.think(&sessions[0]).expect("think"));
}

#[test]
fn leveling_parent_abilities_updates_off_wire_companion_levels() {
    // Dota 7.42a (round-6 127-hero sweep, p0): leveling the parent ability raises its paired
    // companion sub-ability to level 1 as well; DotaOSS leaves these off-wire companions at level 0
    // because linked_rank_parent() omits them.
    let cases: &[(&str, &str, &str)] = &[
        (
            "npc_dota_hero_keeper_of_the_light",
            "keeper_of_the_light_illuminate",
            "keeper_of_the_light_illuminate_end",
        ),
        ("npc_dota_hero_kez", "kez_echo_slash", "kez_falcon_rush"),
        (
            "npc_dota_hero_phoenix",
            "phoenix_icarus_dive",
            "phoenix_icarus_dive_stop",
        ),
        (
            "npc_dota_hero_ringmaster",
            "ringmaster_tame_the_beasts",
            "ringmaster_tame_the_beasts_crack",
        ),
        (
            "npc_dota_hero_rubick",
            "rubick_telekinesis",
            "rubick_telekinesis_land",
        ),
        (
            "npc_dota_hero_rubick",
            "rubick_telekinesis",
            "rubick_telekinesis_land_self",
        ),
        (
            "npc_dota_hero_troll_warlord",
            "troll_warlord_whirling_axes_ranged",
            "troll_warlord_whirling_axes_melee",
        ),
        ("npc_dota_hero_wisp", "wisp_tether", "wisp_tether_break"),
    ];
    for &(hero_key, parent, child) in cases {
        let hero = dotaoss_core::hero_by_key(hero_key).expect("hero");
        let (mut local, mut sessions) = support::local_with_modifiers(
            &[(Team::Radiant, hero), (Team::Dire, HeroId::AXE)],
            Vec::new(),
        );
        let mut learn_lua = workshop_team(
            Team::Radiant,
            SlotId(0),
            hero,
            &format!("function Think() GetBot():ActionImmediate_LevelAbility('{parent}') end"),
        );
        let turn = learn_lua.think(&sessions[0]).expect("learn");
        support::assert_ran_clean(&turn);
        let issued: Vec<_> = turn.bots[0]
            .orders
            .iter()
            .map(|o| crate::support::issue(&mut sessions[0], *o))
            .collect();
        support::step_accepted(&mut local, &mut sessions, &[&issued, &[]]);
        support::advance_sessions(&mut local, &mut sessions, 2);

        let mut check_lua = workshop_team(
            Team::Radiant,
            SlotId(0),
            hero,
            &format!(
                "function Think()
                    local p = GetBot():GetAbilityByName('{parent}')
                    local c = GetBot():GetAbilityByName('{child}')
                    assert(p ~= nil and p:GetLevel() == 1, '{hero_key} {parent} level=' .. tostring(p and p:GetLevel()))
                    assert(c ~= nil and c:GetLevel() == 1, '{hero_key} {child} level=' .. tostring(c and c:GetLevel()) .. ' want=1')
                 end"
            ),
        );
        support::assert_ran_clean(&check_lua.think(&sessions[0]).expect("check"));
    }
}

#[test]
fn remaining_127_hero_starting_levels_max_level_passive_and_required_level_match_dota() {
    // Dota 7.42a (round-6 127-hero sweep): remaining level-1 metadata diffs across all 127 heroes.
    for &(hero, ability) in &[
        ("npc_dota_hero_elder_titan", "elder_titan_move_spirit"),
        ("npc_dota_hero_elder_titan", "elder_titan_return_spirit"),
        ("npc_dota_hero_monkey_king", "monkey_king_untransform"),
    ] {
        assert_body_completes_as(
            hero,
            &format!(
                "local ab = bot:GetAbilityByName('{ability}')
                 assert(ab ~= nil and ab:GetLevel() == 1, '{hero} {ability} level=' .. tostring(ab and ab:GetLevel()) .. ' want=1')"
            ),
        );
    }
    assert_body_completes_as(
        "npc_dota_hero_night_stalker",
        "local ab = bot:GetAbilityByName('night_stalker_hunter_in_the_night')
         assert(ab ~= nil and ab:GetMaxLevel() == 0, 'hunter_in_the_night max_level=' .. tostring(ab and ab:GetMaxLevel()) .. ' want=0')",
    );
    for &(hero, ability, want_passive) in &[
        (
            "npc_dota_hero_batrider",
            "batrider_sticky_napalm_application_damage",
            false,
        ),
        (
            "npc_dota_hero_techies",
            "techies_mutually_assured_destruction",
            true,
        ),
        ("npc_dota_hero_treant", "treant_natures_guise", true),
    ] {
        assert_body_completes_as(
            hero,
            &format!(
                "local ab = bot:GetAbilityByName('{ability}')
                 assert(ab ~= nil and ab:IsPassive() == {want_passive}, '{hero} {ability} IsPassive=' .. tostring(ab and ab:IsPassive()) .. ' want={want_passive}')"
            ),
        );
    }
    assert_body_completes_as(
        "npc_dota_hero_abaddon",
        "local ab = bot:GetAbilityByName('abaddon_withering_mist')
         assert(ab ~= nil and ab:GetHeroLevelRequiredToUpgrade() == 2147483647, 'innate req=' .. tostring(ab and ab:GetHeroLevelRequiredToUpgrade()) .. ' want=2147483647')",
    );
    assert_body_completes_as(
        "npc_dota_hero_drow_ranger",
        "local ab = bot:GetAbilityByName('drow_ranger_frost_arrows')
         assert(ab ~= nil and not ab:IsStealable() and not ab:ProcsMagicStick(), 'frost_arrows stl=' .. tostring(ab:IsStealable()) .. ' stk=' .. tostring(ab:ProcsMagicStick()))",
    );
}

#[test]
fn ward_dispenser_get_secondary_charges_reports_inactive_ward_count() {
    // Dota 7.42a (round-6 probe): item_ward_dispenser carrying 1 Observer and 1 Sentry reports
    // GetCurrentCharges() == 1 and GetSecondaryCharges() == 1. DotaOSS hardcodes GetSecondaryCharges()
    // to 0 even though ItemView.dispenser carries both counts on the wire.
    let (mut local, mut sessions) = support::local_with_modifiers(
        &[(Team::Radiant, HeroId::SVEN), (Team::Dire, HeroId::AXE)],
        Vec::new(),
    );
    local.world_mut().seats[0].gold = 5000;
    let buys: Vec<_> = [ItemId::OBSERVER_WARD, ItemId::SENTRY_WARD]
        .into_iter()
        .map(|item| crate::support::issue(&mut sessions[0], IssuedOrder::hero(Order::Buy { item })))
        .collect();
    support::step_accepted(&mut local, &mut sessions, &[&buys, &[]]);
    support::advance_sessions(&mut local, &mut sessions, 2);

    let mut lua = workshop_team(
        Team::Radiant,
        SlotId(0),
        HeroId::SVEN,
        "function Think()
            local disp = GetBot():GetItemInSlot(0)
            assert(disp ~= nil and disp:GetName() == 'item_ward_dispenser', 'ward dispenser in slot 0')
            assert(disp:GetCurrentCharges() == 1, 'primary charges=' .. disp:GetCurrentCharges())
            assert(disp:GetSecondaryCharges() == 1, 'secondary charges=' .. disp:GetSecondaryCharges() .. ' want=1')
         end",
    );
    support::assert_ran_clean(&lua.think(&sessions[0]).expect("think"));
}
