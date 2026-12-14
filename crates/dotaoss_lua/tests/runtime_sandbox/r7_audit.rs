//! Dota 7.42a (build 6997) conformance tests from the Round-7 Workshop bots audit.
use crate::{
    dota_conformance::{assert_body_completes_as, workshop_team},
    support,
};
use dotaoss_client::IssuedOrder;
use dotaoss_lua::{Limits, ModuleBank};
use dotaoss_proto::{
    AbilityId, AbilitySlot, Cheat, HeroId, ItemId, MapId, ModifierSpec, Order, SlotId, TalentSlot,
    Target, Team, Vec2,
};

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

#[test]
fn r7_roshan_kill_time_is_zero_before_first_kill() {
    // Dota 7.42a: GetRoshanKillTime() returns 0 before Roshan has ever been killed
    // (DotaOSS returns -1000, breaking Workshop IsRoshanAlive() checks).
    let (mut local, mut sessions) = support::local_on_map(&[Team::Radiant, Team::Dire], MapId(0));
    support::advance_sessions(&mut local, &mut sessions, 5);

    let mut lua = workshop_team(
        Team::Radiant,
        SlotId(0),
        HeroId::SHADOW_FIEND,
        "function Think()
            local kt = GetRoshanKillTime()
            assert(kt == 0, 'GetRoshanKillTime before first kill=' .. tostring(kt) .. ' want=0')
         end",
    );
    support::assert_ran_clean(&lua.think(&sessions[0]).expect("pre-kill think"));
}

#[test]
fn r7_roshan_kill_time_after_kill_uses_game_time_not_dota_time() {
    // Dota 7.42a: after Roshan is killed, GetRoshanKillTime() returns the GameTime()
    // timestamp of the kill, not DotaTime() (which subtracts the 90s horn offset).
    let (mut local, mut sessions) = support::local_on_map(&[Team::Radiant, Team::Dire], MapId(0));
    support::advance_sessions(&mut local, &mut sessions, 5);

    let mut post_session = sessions[0].clone();
    support::advance(&mut post_session, |view| {
        view.tick = 3000;
        if let Some(lair) = view.lairs.first_mut() {
            lair.falls = 1;
            lair.fell_at = Some(3000);
        }
    });
    let mut lua = workshop_team(
        Team::Radiant,
        SlotId(0),
        HeroId::SHADOW_FIEND,
        "function Think()
            local kt = GetRoshanKillTime()
            local gt = GameTime()
            local dt = DotaTime()
            assert(gt > dt + 50, 'setup: GameTime must exceed DotaTime by horn offset')
            assert(math.abs(kt - gt) < 0.1,
                'GetRoshanKillTime after kill=' .. tostring(kt) .. ' want GameTime()=' .. tostring(gt) .. ' (DotaTime=' .. tostring(dt) .. ')')
         end",
    );
    support::assert_ran_clean(&lua.think(&post_session).expect("post-kill think"));
}

#[test]
fn r7_mode_assemble_with_humans_generic_is_loaded_and_scheduled() {
    // Dota 7.42a: all-bot matches load and invoke mode_assemble_with_humans_generic.lua
    // (BOT_MODE_ASSEMBLE_WITH_HUMANS == 15) alongside the other mode_*_generic scripts.
    let (_, sessions) = support::local_on_map(&[Team::Radiant, Team::Dire], MapId(0));
    let mut modules = ModuleBank::new(Limits::DEFAULT);
    modules.prepare_workshop();
    modules
        .insert(
            "mode_assemble_with_humans_generic",
            br#"
            function GetDesire()
                return BOT_MODE_DESIRE_ABSOLUTE
            end
            function Think()
                local bot = GetBot()
                assert(bot:GetActiveMode() == BOT_MODE_ASSEMBLE_WITH_HUMANS,
                    'active mode=' .. tostring(bot:GetActiveMode()) .. ' want=' .. tostring(BOT_MODE_ASSEMBLE_WITH_HUMANS))
                bot:Action_MoveToLocation(Vector(128, 256, 0))
            end
            "#,
        )
        .expect("mode_assemble_with_humans_generic");
    let mut lua = support::default_team(Team::Radiant, SlotId(0), HeroId::SHADOW_FIEND);
    lua.set_modules(modules).expect("modules");
    lua.load_pack().expect("pack");
    let turn = lua.think(&sessions[0]).expect("turn");
    support::assert_ran_clean(&turn);
    assert!(
        turn.bots[0]
            .orders
            .iter()
            .any(|issued| matches!(issued.order, Order::Move { .. })),
        "mode_assemble_with_humans_generic Think() must run and emit its Move order, got {:?}",
        turn.bots[0].orders
    );
}

#[test]
fn r7_ability_points_subtracts_learned_talents_and_hits_zero_at_level_30() {
    // Dota 7.42a: GetAbilityPoints() counts total unspent points across abilities, talents,
    // and Attribute Bonus. Learning a talent decrements GetAbilityPoints() by 1, and a level-30
    // hero with all 15 ability ranks, 7 Attribute Bonus ranks, and 8 talents has 0 points left.
    let (mut local, mut sessions) = support::local_with_modifiers(
        &[(Team::Radiant, HeroId::AXE), (Team::Dire, HeroId::SVEN)],
        Vec::new(),
    );
    local.world_mut().cheats = true;
    let lvls = crate::support::issue(
        &mut sessions[0],
        IssuedOrder::hero(Order::Cheat {
            cheat: Cheat::Levels { count: 9 },
        }),
    );
    support::step_accepted(&mut local, &mut sessions, &[&[lvls], &[]]);
    support::advance_sessions(&mut local, &mut sessions, 2);

    let learn_t1 = crate::support::issue(
        &mut sessions[0],
        IssuedOrder::hero(Order::LearnTalent {
            talent: TalentSlot(1),
        }),
    );
    support::step_accepted(&mut local, &mut sessions, &[&[learn_t1], &[]]);
    support::advance_sessions(&mut local, &mut sessions, 2);

    let mut check10 = workshop_team(
        Team::Radiant,
        SlotId(0),
        HeroId::AXE,
        "function Think()
            local bot = GetBot()
            assert(bot:GetLevel() == 10, 'level=' .. bot:GetLevel())
            assert(bot:GetAbilityPoints() == 9,
                'level-10 hero with 1 learned talent must have 9 ability points, got ' .. bot:GetAbilityPoints())
         end",
    );
    support::assert_ran_clean(&check10.think(&sessions[0]).expect("check lvl 10"));

    // Raise to level 30 and max all 4 abilities (15 ranks), all 8 talents, and 7 Attribute Bonus ranks.
    let lvls30 = crate::support::issue(
        &mut sessions[0],
        IssuedOrder::hero(Order::Cheat {
            cheat: Cheat::Levels { count: 20 },
        }),
    );
    support::step_accepted(&mut local, &mut sessions, &[&[lvls30], &[]]);
    for _ in 0..4 {
        for slot in [0u8, 1, 2] {
            let order = crate::support::issue(
                &mut sessions[0],
                IssuedOrder::hero(Order::Learn {
                    slot: AbilitySlot(slot),
                }),
            );
            support::step_accepted(&mut local, &mut sessions, &[&[order], &[]]);
        }
    }
    for _ in 0..3 {
        let order = crate::support::issue(
            &mut sessions[0],
            IssuedOrder::hero(Order::Learn {
                slot: AbilitySlot(3),
            }),
        );
        support::step_accepted(&mut local, &mut sessions, &[&[order], &[]]);
    }
    for talent in [0u8, 2, 3, 4, 5, 6, 7] {
        let order = crate::support::issue(
            &mut sessions[0],
            IssuedOrder::hero(Order::LearnTalent {
                talent: TalentSlot(talent),
            }),
        );
        support::step_accepted(&mut local, &mut sessions, &[&[order], &[]]);
    }
    for _ in 0..7 {
        if let Ok(order) = support::try_issue(
            &mut sessions[0],
            IssuedOrder::hero(Order::LearnAttributeBonus),
        ) {
            local.step(&[&[order], &[]]).expect("step attribute bonus");
            support::advance_sessions(&mut local, &mut sessions, 1);
        }
    }
    support::advance_sessions(&mut local, &mut sessions, 2);

    let mut check30 = workshop_team(
        Team::Radiant,
        SlotId(0),
        HeroId::AXE,
        "function Think()
            local bot = GetBot()
            assert(bot:GetLevel() == 30, 'level=' .. bot:GetLevel())
            assert(bot:GetAbilityPoints() == 0,
                'maxed level-30 hero must have 0 ability points, got ' .. bot:GetAbilityPoints())
         end",
    );
    support::assert_ran_clean(&check30.think(&sessions[0]).expect("check lvl 30"));
}

#[test]
fn r7_level_ability_on_already_learned_or_locked_talent_emits_no_order() {
    // Dota 7.42a: calling ActionImmediate_LevelAbility on an already-learned talent or a tier
    // whose required hero level has not been reached is a silent no-op and must not spam
    // rejected LearnTalent orders.
    let (mut local, mut sessions) = support::local_with_modifiers(
        &[(Team::Radiant, HeroId::AXE), (Team::Dire, HeroId::SVEN)],
        Vec::new(),
    );
    local.world_mut().cheats = true;
    let lvls = crate::support::issue(
        &mut sessions[0],
        IssuedOrder::hero(Order::Cheat {
            cheat: Cheat::Levels { count: 9 },
        }),
    );
    support::step_accepted(&mut local, &mut sessions, &[&[lvls], &[]]);
    let learn_t1 = crate::support::issue(
        &mut sessions[0],
        IssuedOrder::hero(Order::LearnTalent {
            talent: TalentSlot(1),
        }),
    );
    support::step_accepted(&mut local, &mut sessions, &[&[learn_t1], &[]]);
    support::advance_sessions(&mut local, &mut sessions, 2);

    let mut lua = workshop_team(
        Team::Radiant,
        SlotId(0),
        HeroId::AXE,
        "function Think()
            local bot = GetBot()
            local learned_tal = bot:GetTalent(1, 1)
            local locked_tal = bot:GetTalent(2, 0)
            assert(learned_tal ~= nil and learned_tal:GetLevel() == 1, 'setup: tier-1 right talent must already be learned')
            assert(locked_tal ~= nil and locked_tal:GetLevel() == 0, 'setup: tier-2 left talent must be locked at lvl 10')
            bot:ActionImmediate_LevelAbility(learned_tal:GetName())
            bot:ActionImmediate_LevelAbility(locked_tal:GetName())
         end",
    );
    let turn = lua.think(&sessions[0]).expect("think");
    support::assert_ran_clean(&turn);
    assert!(
        turn.bots[0].orders.is_empty(),
        "already-learned or locked talents must not emit LearnTalent orders, got {:?}",
        turn.bots[0].orders
    );
}

#[test]
fn r7_tusk_launch_snowball_is_activated_flips_false_while_rolling() {
    // Dota 7.42a: tusk_launch_snowball:IsActivated() is false while idle, true during the
    // Snowball windup, and flips back to false as soon as the Snowball launches and is rolling.
    let tusk = hero("npc_dota_hero_tusk");
    let (mut local, mut sessions) = support::local_with_modifiers(
        &[(Team::Radiant, tusk), (Team::Dire, HeroId::AXE)],
        Vec::new(),
    );
    local.world_mut().cheats = true;
    let at = support::OPEN_MID;
    let enemy_at = at + Vec2::from_ints(950, 0);
    let setup0: Vec<_> = [
        IssuedOrder::hero(Order::Cheat {
            cheat: Cheat::AllVision { on: true },
        }),
        IssuedOrder::hero(Order::Cheat {
            cheat: Cheat::Levels { count: 5 },
        }),
        IssuedOrder::hero(Order::Cheat {
            cheat: Cheat::Teleport { at },
        }),
        IssuedOrder::hero(Order::Learn {
            slot: AbilitySlot(1),
        }),
    ]
    .into_iter()
    .map(|o| crate::support::issue(&mut sessions[0], o))
    .collect();
    let setup1 = crate::support::issue(
        &mut sessions[1],
        IssuedOrder::hero(Order::Cheat {
            cheat: Cheat::Teleport { at: enemy_at },
        }),
    );
    support::step_accepted(&mut local, &mut sessions, &[&setup0, &[setup1]]);
    support::advance_sessions(&mut local, &mut sessions, 2);

    let axe_id = sessions[0]
        .current()
        .expect("view")
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::AXE))
        .expect("axe visible")
        .id;
    let snowball_slot = ability_slot_of(&sessions[0], AbilityId::SNOWBALL);
    let cast_snowball = crate::support::issue(
        &mut sessions[0],
        IssuedOrder::hero(Order::Cast {
            slot: snowball_slot,
            target: Target::Unit(axe_id),
        }),
    );
    support::step_accepted(&mut local, &mut sessions, &[&[cast_snowball], &[]]);
    support::advance_sessions(&mut local, &mut sessions, 5);

    let mut windup_lua = workshop_team(
        Team::Radiant,
        SlotId(0),
        tusk,
        "function Think()
            local bot = GetBot()
            local launch = bot:GetAbilityByName('tusk_launch_snowball')
            assert(launch ~= nil and not launch:IsHidden(), 'launch visible in windup')
            assert(launch:IsActivated() == true, 'launch IsActivated in windup must be true')
         end",
    );
    support::assert_ran_clean(&windup_lua.think(&sessions[0]).expect("windup think"));

    let launch_slot = ability_slot_of(&sessions[0], AbilityId::LAUNCH_SNOWBALL);
    let cast_launch = crate::support::issue(
        &mut sessions[0],
        IssuedOrder::hero(Order::Cast {
            slot: launch_slot,
            target: Target::None,
        }),
    );
    support::step_accepted(&mut local, &mut sessions, &[&[cast_launch], &[]]);
    support::advance_sessions(&mut local, &mut sessions, 6);

    let mut roll_lua = workshop_team(
        Team::Radiant,
        SlotId(0),
        tusk,
        "function Think()
            local bot = GetBot()
            assert(bot:IsInvulnerable(), 'setup: Tusk must still be rolling inside snowball')
            local launch = bot:GetAbilityByName('tusk_launch_snowball')
            assert(launch ~= nil, 'launch ability handle')
            assert(launch:IsActivated() == false,
                'tusk_launch_snowball:IsActivated() while rolling=' .. tostring(launch:IsActivated()) .. ' want=false')
         end",
    );
    support::assert_ran_clean(&roll_lua.think(&sessions[0]).expect("roll think"));
}

#[test]
fn r7_snapfire_gobble_up_is_activated_flips_false_while_belly_is_full() {
    // Dota 7.42a: with Aghanim's Scepter, snapfire_gobble_up:IsActivated() is true while idle,
    // flips to false while holding a creep in her belly (when snapfire_spit_creep flips true),
    // and returns to true after spitting the creep out.
    let snapfire = hero("npc_dota_hero_snapfire");
    let (mut local, mut sessions) = support::local_with_modifiers(
        &[(Team::Radiant, snapfire), (Team::Dire, HeroId::AXE)],
        Vec::new(),
    );
    local.world_mut().cheats = true;
    let at = support::OPEN_MID;
    let setup: Vec<_> = [
        IssuedOrder::hero(Order::Cheat {
            cheat: Cheat::Levels { count: 5 },
        }),
        IssuedOrder::hero(Order::Cheat {
            cheat: Cheat::Teleport { at },
        }),
        IssuedOrder::hero(Order::Cheat {
            cheat: Cheat::Item {
                item: item("item_ultimate_scepter"),
            },
        }),
        IssuedOrder::hero(Order::Cheat {
            cheat: Cheat::CreateCreeps {
                enemy: false,
                at: at + Vec2::from_ints(60, 0),
            },
        }),
    ]
    .into_iter()
    .map(|o| crate::support::issue(&mut sessions[0], o))
    .collect();
    support::step_accepted(&mut local, &mut sessions, &[&setup, &[]]);
    support::advance_sessions(&mut local, &mut sessions, 2);

    let creep_id = sessions[0]
        .current()
        .expect("view")
        .units
        .iter()
        .find(|u| u.team == Team::Radiant && dotaoss_core::kind_def(u.kind).creep)
        .expect("allied creep visible")
        .id;
    let gobble_slot = ability_slot_of(&sessions[0], AbilityId::GOBBLE_UP);
    let cast_gobble = crate::support::issue(
        &mut sessions[0],
        IssuedOrder::hero(Order::Cast {
            slot: gobble_slot,
            target: Target::Unit(creep_id),
        }),
    );
    support::step_accepted(&mut local, &mut sessions, &[&[cast_gobble], &[]]);
    // Gobble Up reaches 150 plus the creep's hull, measured from Snapfire's centre: the creeps
    // stand within it, or she would chase a marching creep she cannot catch. She swallows it
    // after her cast point and the creep leaves the view.
    for _ in 0..60 {
        let swallowed = sessions[0]
            .current()
            .expect("view")
            .units
            .iter()
            .all(|u| u.id != creep_id);
        if swallowed {
            break;
        }
        support::advance_sessions(&mut local, &mut sessions, 1);
    }

    let mut belly_lua = workshop_team(
        Team::Radiant,
        SlotId(0),
        snapfire,
        "function Think()
            local bot = GetBot()
            local gobble = bot:GetAbilityByName('snapfire_gobble_up')
            local spit = bot:GetAbilityByName('snapfire_spit_creep')
            assert(spit ~= nil and spit:IsActivated() == true, 'setup: spit_creep must be activated with creep in belly')
            assert(gobble ~= nil and gobble:IsActivated() == false,
                'snapfire_gobble_up:IsActivated() with creep in belly=' .. tostring(gobble and gobble:IsActivated()) .. ' want=false')
         end",
    );
    support::assert_ran_clean(&belly_lua.think(&sessions[0]).expect("belly think"));
}

#[test]
fn r7_night_stalker_midnight_feast_is_not_passive() {
    // Dota 7.42a (127-hero sweep): night_stalker_midnight_feast is active UNIT_TARGET
    // (IsPassive() == false, GetBehavior() == 8), whereas DotaOSS reports IsPassive() == true.
    assert_body_completes_as(
        "npc_dota_hero_night_stalker",
        "local ab = bot:GetAbilityByName('night_stalker_midnight_feast')
         assert(ab ~= nil, 'missing night_stalker_midnight_feast')
         assert(ab:IsPassive() == false, 'night_stalker_midnight_feast IsPassive=' .. tostring(ab:IsPassive()) .. ' want=false')
         assert(ab:GetBehavior() == 8, 'night_stalker_midnight_feast GetBehavior=' .. ab:GetBehavior() .. ' want=8')",
    );
}

#[test]
fn r7_bristleback_scepter_flips_is_passive_and_get_behavior() {
    // Dota 7.42a: bristleback_bristleback is passive without Scepter (IsPassive() == true,
    // GetBehavior() == 2) and flips to active POINT without PASSIVE while carrying Aghanim's
    // Scepter (IsPassive() == false, GetBehavior() == 8390672).
    let bristle = hero("npc_dota_hero_bristleback");
    let (mut local, mut sessions) = support::local_with_modifiers(
        &[(Team::Radiant, bristle), (Team::Dire, HeroId::AXE)],
        Vec::new(),
    );
    local.world_mut().cheats = true;
    let learn = crate::support::issue(
        &mut sessions[0],
        IssuedOrder::hero(Order::Learn {
            slot: AbilitySlot(2),
        }),
    );
    support::step_accepted(&mut local, &mut sessions, &[&[learn], &[]]);
    support::advance_sessions(&mut local, &mut sessions, 2);

    let mut noscep_lua = workshop_team(
        Team::Radiant,
        SlotId(0),
        bristle,
        "function Think()
            local ab = GetBot():GetAbilityByName('bristleback_bristleback')
            assert(ab ~= nil and ab:IsPassive() == true, 'without Scepter IsPassive must be true')
            assert(ab:GetBehavior() == 2, 'without Scepter GetBehavior=' .. ab:GetBehavior() .. ' want=2')
         end",
    );
    support::assert_ran_clean(&noscep_lua.think(&sessions[0]).expect("no scepter think"));

    let scepter = crate::support::issue(
        &mut sessions[0],
        IssuedOrder::hero(Order::Cheat {
            cheat: Cheat::Item {
                item: item("item_ultimate_scepter"),
            },
        }),
    );
    support::step_accepted(&mut local, &mut sessions, &[&[scepter], &[]]);
    support::advance_sessions(&mut local, &mut sessions, 2);

    let mut scep_lua = workshop_team(
        Team::Radiant,
        SlotId(0),
        bristle,
        "function Think()
            local ab = GetBot():GetAbilityByName('bristleback_bristleback')
            assert(ab ~= nil, 'missing bristleback_bristleback')
            assert(ab:IsPassive() == false, 'with Scepter IsPassive=' .. tostring(ab:IsPassive()) .. ' want=false')
            assert(bit.band(ab:GetBehavior(), ABILITY_BEHAVIOR_PASSIVE) == 0,
                'with Scepter GetBehavior must clear PASSIVE: ' .. ab:GetBehavior())
            assert(bit.band(ab:GetBehavior(), ABILITY_BEHAVIOR_POINT) ~= 0,
                'with Scepter GetBehavior must include POINT: ' .. ab:GetBehavior())
         end",
    );
    support::assert_ran_clean(&scep_lua.think(&sessions[0]).expect("scepter think"));
}

#[test]
fn r7_get_behavior_matches_dota_742a_script_flags_and_hidden_bits() {
    // Dota 7.42a (127-hero sweep):
    // - special_bonus_attributes has GetBehavior() == 3 (HIDDEN | PASSIVE).
    // - Shard/Scepter granted abilities retain HIDDEN bit 1 in GetBehavior() (e.g. lina_flame_cloak == 2053).
    // - Core abilities expose exact script behavior flags (no spurious UNIT_TARGET on Firestorm,
    //   CHANNELLED on Multishot, UNIT_TARGET on Force of Nature, VECTOR_TARGETING on Stroke/Call Down,
    //   ROOT_DISABLES on Tricks of the Trade, DONT_CANCEL_CHANNEL on Life Drain).
    let cases: &[(&str, &str, u32)] = &[
        ("npc_dota_hero_lina", "special_bonus_attributes", 3),
        ("npc_dota_hero_lina", "lina_flame_cloak", 2053),
        (
            "npc_dota_hero_abyssal_underlord",
            "abyssal_underlord_firestorm",
            48,
        ),
        ("npc_dota_hero_drow_ranger", "drow_ranger_multishot", 1168),
        ("npc_dota_hero_furion", "furion_force_of_nature", 8),
        (
            "npc_dota_hero_grimstroke",
            "grimstroke_dark_artistry",
            1_073_741_840,
        ),
        (
            "npc_dota_hero_gyrocopter",
            "gyrocopter_call_down",
            1_073_741_872,
        ),
        ("npc_dota_hero_pugna", "pugna_life_drain", 671_088_776),
        ("npc_dota_hero_riki", "riki_tricks_of_the_trade", 524_464),
    ];
    for &(hero_key, ab_name, want) in cases {
        assert_body_completes_as(
            hero_key,
            &format!(
                "local ab = bot:GetAbilityByName('{ab_name}')
                 assert(ab ~= nil, '{hero_key} missing {ab_name}')
                 assert(ab:GetBehavior() == {want},
                     '{hero_key} {ab_name} GetBehavior=' .. ab:GetBehavior() .. ' want={want}')"
            ),
        );
    }
}

#[test]
fn r7_has_silence_detects_puck_waning_rift_and_respects_cooldown() {
    // Dota 7.42a: Puck with puck_waning_rift lvl 1 returns HasSilence(false) == true and
    // HasSilence(true) == true when ready, flipping HasSilence(true) -> false while on cooldown.
    let (mut local, mut sessions) = support::local_with_modifiers(
        &[(Team::Radiant, HeroId::PUCK), (Team::Dire, HeroId::AXE)],
        Vec::new(),
    );
    local.world_mut().cheats = true;
    let at = support::OPEN_MID;
    let setup: Vec<_> = [
        IssuedOrder::hero(Order::Cheat {
            cheat: Cheat::Teleport { at },
        }),
        IssuedOrder::hero(Order::Learn {
            slot: AbilitySlot(1),
        }),
    ]
    .into_iter()
    .map(|o| crate::support::issue(&mut sessions[0], o))
    .collect();
    support::step_accepted(&mut local, &mut sessions, &[&setup, &[]]);
    support::advance_sessions(&mut local, &mut sessions, 2);

    let mut ready_lua = workshop_team(
        Team::Radiant,
        SlotId(0),
        HeroId::PUCK,
        "function Think()
            local bot = GetBot()
            assert(bot:HasSilence(false) == true, 'Puck Waning Rift HasSilence(false) must be true')
            assert(bot:HasSilence(true) == true, 'Puck Waning Rift HasSilence(true) must be true when ready')
         end",
    );
    support::assert_ran_clean(&ready_lua.think(&sessions[0]).expect("puck ready think"));

    let cast = crate::support::issue(
        &mut sessions[0],
        IssuedOrder::hero(Order::Cast {
            slot: AbilitySlot(1),
            target: Target::Pos(at + Vec2::from_ints(150, 0)),
        }),
    );
    support::step_accepted(&mut local, &mut sessions, &[&[cast], &[]]);
    support::advance_sessions(&mut local, &mut sessions, 6);

    let mut cd_lua = workshop_team(
        Team::Radiant,
        SlotId(0),
        HeroId::PUCK,
        "function Think()
            local bot = GetBot()
            assert(bot:HasSilence(false) == true, 'Puck HasSilence(false) must stay true on cooldown')
            assert(bot:HasSilence(true) == false, 'Puck HasSilence(true) must flip false on cooldown')
         end",
    );
    support::assert_ran_clean(&cd_lua.think(&sessions[0]).expect("puck cd think"));
}

#[test]
fn r7_get_stun_duration_detects_sven_storm_bolt_and_respects_cooldown() {
    // Dota 7.42a: Sven with sven_storm_bolt lvl 1 (KV key bolt_stun_duration) returns
    // GetStunDuration(false) == 1.0 and GetStunDuration(true) == 1.0 when ready, flipping
    // GetStunDuration(true) -> 0 while on cooldown.
    let (mut local, mut sessions) = support::local_with_modifiers(
        &[(Team::Radiant, HeroId::SVEN), (Team::Dire, HeroId::AXE)],
        Vec::new(),
    );
    local.world_mut().cheats = true;
    let at = support::OPEN_MID;
    let setup0: Vec<_> = [
        IssuedOrder::hero(Order::Cheat {
            cheat: Cheat::AllVision { on: true },
        }),
        IssuedOrder::hero(Order::Cheat {
            cheat: Cheat::Teleport { at },
        }),
        IssuedOrder::hero(Order::Learn {
            slot: AbilitySlot(0),
        }),
    ]
    .into_iter()
    .map(|o| crate::support::issue(&mut sessions[0], o))
    .collect();
    let setup1 = crate::support::issue(
        &mut sessions[1],
        IssuedOrder::hero(Order::Cheat {
            cheat: Cheat::Teleport {
                at: at + Vec2::from_ints(250, 0),
            },
        }),
    );
    support::step_accepted(&mut local, &mut sessions, &[&setup0, &[setup1]]);
    support::advance_sessions(&mut local, &mut sessions, 2);

    let mut ready_lua = workshop_team(
        Team::Radiant,
        SlotId(0),
        HeroId::SVEN,
        "function Think()
            local bot = GetBot()
            assert(math.abs(bot:GetStunDuration(false) - 1.0) < 0.01,
                'Sven Storm Bolt lvl 1 GetStunDuration(false)=' .. bot:GetStunDuration(false) .. ' want=1.0')
            assert(math.abs(bot:GetStunDuration(true) - 1.0) < 0.01,
                'Sven Storm Bolt lvl 1 GetStunDuration(true)=' .. bot:GetStunDuration(true) .. ' want=1.0')
         end",
    );
    support::assert_ran_clean(&ready_lua.think(&sessions[0]).expect("sven ready think"));

    let axe_id = sessions[0]
        .current()
        .expect("view")
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::AXE))
        .expect("axe visible")
        .id;
    let cast = crate::support::issue(
        &mut sessions[0],
        IssuedOrder::hero(Order::Cast {
            slot: AbilitySlot(0),
            target: Target::Unit(axe_id),
        }),
    );
    support::step_accepted(&mut local, &mut sessions, &[&[cast], &[]]);
    support::advance_sessions(&mut local, &mut sessions, 12);

    let mut cd_lua = workshop_team(
        Team::Radiant,
        SlotId(0),
        HeroId::SVEN,
        "function Think()
            local bot = GetBot()
            assert(math.abs(bot:GetStunDuration(false) - 1.0) < 0.01,
                'Sven GetStunDuration(false) must stay 1.0 on cooldown')
            assert(bot:GetStunDuration(true) == 0,
                'Sven GetStunDuration(true) must flip 0 on cooldown, got ' .. bot:GetStunDuration(true))
         end",
    );
    support::assert_ran_clean(&cd_lua.think(&sessions[0]).expect("sven cd think"));
}

#[test]
fn r7_workshop_ping_off_map_and_nan_does_not_raise() {
    // Dota 7.42a: ActionImmediate_Ping with off-map or NaN coordinates silently ignores the ping
    // without raising a Lua error.
    let (_, sessions) = support::local_with_modifiers(
        &[(Team::Radiant, HeroId::SVEN), (Team::Dire, HeroId::AXE)],
        Vec::new(),
    );
    let mut lua = workshop_team(
        Team::Radiant,
        SlotId(0),
        HeroId::SVEN,
        "function Think()
            local bot = GetBot()
            bot:ActionImmediate_Ping(1000000, 1000000, true)
            bot:ActionImmediate_Ping(0/0, 0/0, true)
         end",
    );
    support::assert_ran_clean(&lua.think(&sessions[0]).expect("ping think"));
}

#[test]
fn r7_workshop_use_ability_on_uncastable_handle_does_not_raise() {
    // Dota 7.42a: Action_UseAbility on an uncastable sub-ability (idle puck_ethereal_jaunt) or
    // special_bonus_attributes silently ignores the cast without raising 'ability has no cast slot'.
    let (_, sessions) = support::local_with_modifiers(
        &[(Team::Radiant, HeroId::PUCK), (Team::Dire, HeroId::AXE)],
        Vec::new(),
    );
    let mut lua = workshop_team(
        Team::Radiant,
        SlotId(0),
        HeroId::PUCK,
        "function Think()
            local bot = GetBot()
            local jaunt = bot:GetAbilityByName('puck_ethereal_jaunt')
            local attr = bot:GetAbilityByName('special_bonus_attributes')
            assert(jaunt ~= nil and attr ~= nil, 'setup: jaunt and attr present')
            bot:Action_UseAbility(jaunt)
            bot:Action_UseAbility(attr)
         end",
    );
    support::assert_ran_clean(&lua.think(&sessions[0]).expect("uncastable think"));
}

#[test]
fn r7_workshop_use_ability_on_unknown_tree_does_not_raise() {
    // Dota 7.42a: Action_UseAbilityOnTree with an unknown or felled tree ID (-1, 99999) silently
    // ignores the cast without raising 'unknown tree identity'.
    let (mut local, mut sessions) = support::local_with_modifiers(
        &[(Team::Radiant, HeroId::SVEN), (Team::Dire, HeroId::AXE)],
        Vec::new(),
    );
    local.world_mut().seats[0].gold = 5000;
    let buy = crate::support::issue(
        &mut sessions[0],
        IssuedOrder::hero(Order::Buy {
            item: ItemId::TANGO,
        }),
    );
    support::step_accepted(&mut local, &mut sessions, &[&[buy], &[]]);
    support::advance_sessions(&mut local, &mut sessions, 2);

    let mut lua = workshop_team(
        Team::Radiant,
        SlotId(0),
        HeroId::SVEN,
        "function Think()
            local bot = GetBot()
            local tango = bot:GetItemInSlot(0)
            assert(tango ~= nil and tango:GetName() == 'item_tango', 'setup: tango in slot 0')
            bot:Action_UseAbilityOnTree(tango, -1)
            bot:Action_UseAbilityOnTree(tango, 99999)
         end",
    );
    support::assert_ran_clean(&lua.think(&sessions[0]).expect("tree think"));
}

#[test]
fn r7_workshop_modifier_reads_missing_out_of_range_and_dead_ally_return_empty_and_neg_one() {
    // Dota 7.42a: GetModifierName and GetModifierRemainingDuration return "" and -1 for missing
    // in-bounds indices, out-of-range indices (-1, 99), and dead-ally handles without raising.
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
        "allied Sven must be dead before checking dead-ally modifier queries"
    );

    let mut lua = workshop_team(
        Team::Radiant,
        SlotId(0),
        HeroId::PUCK,
        "function Think()
            local bot = GetBot()
            local n = bot:NumModifiers()
            assert(bot:GetModifierName(n) == '', 'missing in-bounds name')
            assert(bot:GetModifierRemainingDuration(n) == -1,
                'missing in-bounds remaining duration=' .. tostring(bot:GetModifierRemainingDuration(n)) .. ' want=-1')
            assert(bot:GetModifierName(99) == '', 'out-of-range 99 name')
            assert(bot:GetModifierRemainingDuration(99) == -1, 'out-of-range 99 duration')
            assert(bot:GetModifierName(-1) == '', 'negative -1 name')
            assert(bot:GetModifierRemainingDuration(-1) == -1, 'negative -1 duration')

            local ally = GetTeamMember(2)
            assert(ally ~= nil and not ally:IsAlive(), 'setup: dead ally handle')
            assert(type(ally:GetModifierName(0)) == 'string', 'dead ally GetModifierName(0)')
            assert(type(ally:GetModifierRemainingDuration(0)) == 'number', 'dead ally GetModifierRemainingDuration(0)')
         end",
    );
    support::assert_ran_clean(&lua.think(&sessions[0]).expect("modifier think"));
}

#[test]
fn r7_default_attack_mode_sets_bot_target_to_enemy_hero() {
    // Dota 7.42a: when a pack delegates BOT_MODE_ATTACK to the engine default bot (no
    // mode_attack_generic.lua), entering BOT_MODE_ATTACK immediately populates bot:GetTarget()
    // with the enemy hero being attacked.
    let (mut local, mut sessions) = support::local_with_modifiers(
        &[(Team::Radiant, HeroId::SVEN), (Team::Dire, HeroId::AXE)],
        Vec::new(),
    );
    local.world_mut().cheats = true;
    let at = support::OPEN_MID;
    let setup_rad: Vec<_> = [
        IssuedOrder::hero(Order::Cheat {
            cheat: Cheat::StartGame,
        }),
        IssuedOrder::hero(Order::Cheat {
            cheat: Cheat::Teleport { at },
        }),
    ]
    .into_iter()
    .map(|o| crate::support::issue(&mut sessions[0], o))
    .collect();
    let setup_dire = crate::support::issue(
        &mut sessions[1],
        IssuedOrder::hero(Order::Cheat {
            cheat: Cheat::Teleport {
                at: at + Vec2::from_ints(200, 0),
            },
        }),
    );
    support::step_accepted(&mut local, &mut sessions, &[&setup_rad, &[setup_dire]]);
    support::advance_sessions(&mut local, &mut sessions, 5);

    let mut modules = ModuleBank::new(Limits::DEFAULT);
    modules.prepare_workshop();
    for suppressed in [
        "mode_laning_generic",
        "mode_retreat_generic",
        "mode_push_tower_top_generic",
        "mode_push_tower_mid_generic",
        "mode_push_tower_bot_generic",
        "mode_defend_tower_top_generic",
        "mode_defend_tower_mid_generic",
        "mode_defend_tower_bot_generic",
    ] {
        modules
            .insert(suppressed, b"function GetDesire() return 0.0 end")
            .expect("insert mode");
    }
    modules
        .insert(
            "ability_item_usage_generic",
            br#"
            function AbilityUsageThink()
                local bot = GetBot()
                assert(bot:GetActiveMode() == BOT_MODE_ATTACK,
                    'setup: expected BOT_MODE_ATTACK, got ' .. tostring(bot:GetActiveMode()))
                local tgt = bot:GetTarget()
                assert(tgt ~= nil, 'default BOT_MODE_ATTACK left bot:GetTarget() == nil')
                assert(tgt:GetUnitName() == 'npc_dota_hero_axe',
                    'default BOT_MODE_ATTACK target=' .. tostring(tgt:GetUnitName()))
            end
            "#,
        )
        .expect("insert ability_item_usage_generic");

    let mut team = support::default_team(Team::Radiant, SlotId(0), HeroId::SVEN);
    team.set_modules(modules).expect("modules");
    team.load_pack().expect("pack");

    for _ in 0..3 {
        let turn = team.think(&sessions[0]).expect("attack think");
        support::assert_ran_clean(&turn);
        let frames: Vec<_> = turn.bots[0]
            .orders
            .iter()
            .cloned()
            .filter_map(|order| support::try_issue(&mut sessions[0], order).ok())
            .collect();
        support::step_accepted(&mut local, &mut sessions, &[&frames, &[]]);
    }
}

#[test]
fn r7_action_delay_and_queue_delay_report_delay_type_and_hold_queued_actions() {
    // Dota 7.42a: Action_Delay / ActionQueue_Delay set GetCurrentActionType() to
    // BOT_ACTION_TYPE_DELAY (11), occupy the action queue, and hold subsequent queued actions
    // until the delay elapses (DotaOSS currently treats all Action*_Delay calls as no-ops).
    let (mut local, mut sessions) = support::local_with_modifiers(
        &[(Team::Radiant, HeroId::LINA), (Team::Dire, HeroId::AXE)],
        Vec::new(),
    );
    local.world_mut().cheats = true;
    let tp = crate::support::issue(
        &mut sessions[0],
        IssuedOrder::hero(Order::Cheat {
            cheat: Cheat::Teleport {
                at: support::OPEN_MID,
            },
        }),
    );
    support::step_accepted(&mut local, &mut sessions, &[&[tp], &[]]);
    support::advance_sessions(&mut local, &mut sessions, 3);

    let mut lua = workshop_team(
        Team::Radiant,
        SlotId(0),
        HeroId::LINA,
        r#"
        local tick = 0
        local start_x = nil
        function Think()
            local bot = GetBot()
            tick = tick + 1
            if tick == 1 then
                start_x = bot:GetLocation().x
                bot:Action_ClearActions(false)
                bot:ActionQueue_Delay(1.0)
                bot:ActionQueue_MoveToLocation(bot:GetLocation() + Vector(800, 0, 0))
                assert(bot:GetCurrentActionType() == BOT_ACTION_TYPE_DELAY,
                    'after ActionQueue_Delay(1.0): current=' .. tostring(bot:GetCurrentActionType()) .. ' want=11')
                assert(bot:NumQueuedActions() >= 1,
                    'after ActionQueue_Delay + QueueMove: queued=' .. tostring(bot:NumQueuedActions()))
            elseif tick == 10 then
                -- 0.30s into a 1.0s delay: must still be waiting, not walking.
                assert(bot:GetCurrentActionType() == BOT_ACTION_TYPE_DELAY,
                    'mid-delay tick 10: current=' .. tostring(bot:GetCurrentActionType()) .. ' want=11')
                assert(math.abs(bot:GetLocation().x - start_x) < 10,
                    'mid-delay tick 10: moved early dx=' .. tostring(bot:GetLocation().x - start_x))
            elseif tick == 45 then
                -- 1.47s after a 1.0s delay: queued move must have started.
                assert(bot:GetLocation().x > start_x + 40,
                    'post-delay tick 45: failed to resume queued move dx=' .. tostring(bot:GetLocation().x - start_x))
            end
        end
        "#,
    );

    for _ in 0..45 {
        let turn = lua.think(&sessions[0]).expect("delay think");
        support::assert_ran_clean(&turn);
        let frames: Vec<_> = turn.bots[0]
            .orders
            .iter()
            .cloned()
            .filter_map(|order| support::try_issue(&mut sessions[0], order).ok())
            .collect();
        support::step_accepted(&mut local, &mut sessions, &[&frames, &[]]);
    }
}

#[test]
fn r7_action_drop_item_and_pick_up_item_track_action_types_and_queue() {
    // Dota 7.42a: Action_DropItem reports BOT_ACTION_TYPE_DROP_ITEM (9), Action_PickUpItem
    // reports BOT_ACTION_TYPE_PICK_UP_ITEM (8), and ActionQueue_DropItem queues behind an active
    // action in BotActions (DotaOSS bypasses BotActions and leaves GetCurrentActionType() == 0).
    let (mut local, mut sessions) = support::local_with_modifiers(
        &[(Team::Radiant, HeroId::BANE), (Team::Dire, HeroId::AXE)],
        Vec::new(),
    );
    local.world_mut().cheats = true;
    let setup: Vec<_> = [
        IssuedOrder::hero(Order::Cheat {
            cheat: Cheat::Teleport {
                at: support::OPEN_MID,
            },
        }),
        IssuedOrder::hero(Order::Cheat {
            cheat: Cheat::Item {
                item: item("item_branches"),
            },
        }),
    ]
    .into_iter()
    .map(|o| crate::support::issue(&mut sessions[0], o))
    .collect();
    support::step_accepted(&mut local, &mut sessions, &[&setup, &[]]);
    support::advance_sessions(&mut local, &mut sessions, 3);

    let mut lua = workshop_team(
        Team::Radiant,
        SlotId(0),
        HeroId::BANE,
        r#"
        local stage = 0
        function Think()
            local bot = GetBot()
            if stage == 0 then
                local slot = bot:FindItemSlot('item_branches')
                local it = bot:GetItemInSlot(slot)
                assert(it ~= nil, 'setup: item_branches missing')
                bot:Action_MoveToLocation(bot:GetLocation() + Vector(300, 0, 0))
                bot:ActionQueue_DropItem(it, bot:GetLocation() + Vector(450, 0, 0))
                assert(bot:NumQueuedActions() >= 1,
                    'ActionQueue_DropItem must enter action queue; queued=' .. tostring(bot:NumQueuedActions()))
                bot:Action_DropItem(it, bot:GetLocation() + Vector(450, 0, 0))
                assert(bot:GetCurrentActionType() == BOT_ACTION_TYPE_DROP_ITEM,
                    'Action_DropItem current=' .. tostring(bot:GetCurrentActionType()) .. ' want=9')
                stage = 1
            elseif stage == 1 then
                local dl = GetDroppedItemList()
                if #dl >= 1 then
                    bot:Action_PickUpItem(dl[1].item)
                    assert(bot:GetCurrentActionType() == BOT_ACTION_TYPE_PICK_UP_ITEM,
                        'Action_PickUpItem current=' .. tostring(bot:GetCurrentActionType()) .. ' want=8')
                    stage = 2
                end
            end
        end
        "#,
    );

    for _ in 0..90 {
        let turn = lua.think(&sessions[0]).expect("drop/pickup think");
        support::assert_ran_clean(&turn);
        let frames: Vec<_> = turn.bots[0]
            .orders
            .iter()
            .cloned()
            .filter_map(|order| support::try_issue(&mut sessions[0], order).ok())
            .collect();
        support::step_accepted(&mut local, &mut sessions, &[&frames, &[]]);
    }
}

#[test]
fn r7_get_avoidance_zones_exposes_active_enemy_jakiro_macropyre() {
    // Dota 7.42a: GetAvoidanceZones() returns active visible enemy ground hazards such as
    // Jakiro's Macropyre (location, radius > 0, ability/caster), whereas DotaOSS hardcodes {}.
    let (mut local, mut sessions) = support::local_with_modifiers(
        &[
            (Team::Radiant, HeroId::ALCHEMIST),
            (Team::Dire, HeroId::JAKIRO),
        ],
        Vec::new(),
    );
    local.world_mut().cheats = true;
    let at = support::OPEN_MID;
    let setup_alch = crate::support::issue(
        &mut sessions[0],
        IssuedOrder::hero(Order::Cheat {
            cheat: Cheat::Teleport { at },
        }),
    );
    let setup_jak: Vec<_> = [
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
    support::step_accepted(&mut local, &mut sessions, &[&[setup_alch], &setup_jak]);
    support::advance_sessions(&mut local, &mut sessions, 2);

    let macro_slot = ability_slot_of(&sessions[1], AbilityId::MACROPYRE);
    let learn_macro = crate::support::issue(
        &mut sessions[1],
        IssuedOrder::hero(Order::Learn { slot: macro_slot }),
    );
    support::step_accepted(&mut local, &mut sessions, &[&[], &[learn_macro]]);
    support::advance_sessions(&mut local, &mut sessions, 1);

    let cast_macro = crate::support::issue(
        &mut sessions[1],
        IssuedOrder::hero(Order::Cast {
            slot: macro_slot,
            target: Target::Pos(at),
        }),
    );
    support::step_accepted(&mut local, &mut sessions, &[&[], &[cast_macro]]);
    support::advance_sessions(&mut local, &mut sessions, 25);

    let mut lua = workshop_team(
        Team::Radiant,
        SlotId(0),
        HeroId::ALCHEMIST,
        r#"
        function Think()
            local zs = GetAvoidanceZones()
            assert(#zs >= 1, 'GetAvoidanceZones() returned empty table during visible enemy Macropyre')
            local z = zs[1]
            assert(z.location ~= nil, 'avoidance zone missing location')
            assert(type(z.radius) == 'number' and z.radius >= 200,
                'avoidance zone radius=' .. tostring(z.radius) .. ' want >= 200')
        end
        "#,
    );
    support::assert_ran_clean(&lua.think(&sessions[0]).expect("avoidance think"));
}
