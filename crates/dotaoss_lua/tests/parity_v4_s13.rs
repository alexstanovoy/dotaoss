//! Round v4 part 13 `dotaoss_lua` bot API and runtime contract tests.

mod support;

use dotaoss_client::IssuedOrder;
use dotaoss_lua::{Limits, ModuleBank, ScriptKind};
use dotaoss_proto::{AbilityId, AbilitySlot, Cheat, HeroId, ItemId, Order, SlotId, Target, Team};

/// S13-33: `HasInvisibility(true)` must return `false` when the hero's invisibility ability
/// (Mirana Moonlight Shadow) is on cooldown, while `HasInvisibility(false)` remains `true`.
#[test]
fn s13_33_lua_has_invisibility_respects_check_cooldown_argument() {
    let (mut local, mut sessions) = support::local_with_modifiers(
        &[(Team::Radiant, HeroId::MIRANA), (Team::Dire, HeroId::AXE)],
        Vec::new(),
    );
    {
        let world = local.world_mut();
        world.cheats = true;
        world.cheat(SlotId(0), None, Cheat::Levels { count: 5 }, &mut Vec::new());
    }
    let streams = local.step(&[&[], &[]]).expect("setup: step levels");
    for (session, stream) in sessions.iter_mut().zip(streams) {
        support::fold(session, stream);
    }
    let ult_slot = sessions[0]
        .own_hero()
        .expect("setup: Mirana hero")
        .abilities
        .iter()
        .position(|ab| ab.id == AbilityId::MOONLIGHT_SHADOW)
        .expect("setup: Moonlight Shadow slot");
    let ult_slot = AbilitySlot(u8::try_from(ult_slot).expect("ability slot"));
    support::step_issued(
        &mut local,
        &mut sessions,
        0,
        &[IssuedOrder::hero(Order::Learn { slot: ult_slot })],
    );

    let mut lua = support::default_team(Team::Radiant, SlotId(0), HeroId::MIRANA);
    let mut bank = ModuleBank::new(Limits::DEFAULT);
    bank.prepare_workshop();
    lua.set_modules(bank).expect("setup: Workshop bindings");
    let source = r#"
        local phase = 0
        function Think()
            phase = phase + 1
            local bot = GetBot()
            if phase == 1 then
                assert(bot:HasInvisibility(false), 'setup: HasInvisibility(false) must be true with Moonlight Shadow learned')
                assert(bot:HasInvisibility(true), 'setup: HasInvisibility(true) must be true when Moonlight Shadow is ready')
            else
                assert(bot:HasInvisibility(false), 'HasInvisibility(false) must stay true while Moonlight Shadow is on cooldown')
                assert(not bot:HasInvisibility(true),
                    'HasInvisibility(true) must return false when Moonlight Shadow is on cooldown')
            end
        end
    "#;
    lua.add_script(
        SlotId(0),
        ScriptKind::Takeover,
        "has_invis_cd",
        source.as_bytes(),
    )
    .expect("setup: script");

    // Phase 1: Moonlight Shadow learned & ready -> both HasInvisibility(false) and (true) are true.
    let turn_ready = lua.think(&sessions[0]).expect("setup: think ready");
    support::assert_ran_clean(&turn_ready);

    // Cast Moonlight Shadow to put it on cooldown, then advance past its cast point.
    support::step_issued(
        &mut local,
        &mut sessions,
        0,
        &[IssuedOrder::hero(Order::Cast {
            slot: ult_slot,
            target: Target::None,
        })],
    );
    support::advance_sessions(&mut local, &mut sessions, 25);
    let ult_cd =
        sessions[0].own_hero().expect("Mirana").abilities[usize::from(ult_slot.0)].cooldown_left;
    assert!(
        ult_cd > 0,
        "setup: Moonlight Shadow must be on cooldown after casting (got cooldown_left={ult_cd})"
    );

    // Phase 2: Moonlight Shadow on cooldown -> HasInvisibility(false)==true, HasInvisibility(true)==false.
    let turn_cd = lua
        .think(&sessions[0])
        .expect("think HasInvisibility on CD");
    support::assert_ran_clean(&turn_cd);
}

/// S13-34: `TeamThink` must not bind Seat 0 as `GetBot()` or emit hero orders for Seat 0.
#[test]
fn s13_34_lua_team_think_does_not_bind_seat_zero_as_get_bot() {
    let (_local, sessions) = support::local(&[Team::Radiant, Team::Radiant, Team::Dire]);

    let mut lua = support::sf_slots_team(Team::Radiant, &[0, 1], Limits::DEFAULT);
    let mut bank = ModuleBank::new(Limits::DEFAULT);
    bank.prepare_workshop();
    lua.set_modules(bank).expect("setup: Workshop bindings");
    let source = r#"
        function TeamThink()
            local bot = GetBot()
            assert(bot == nil,
                'TeamThink must not bind seat 0 as GetBot() (got non-nil bot handle)')
        end
    "#;
    lua.add_script(
        SlotId(0),
        ScriptKind::TeamDesires,
        "team_think_no_bot",
        source.as_bytes(),
    )
    .expect("setup: team script");

    let turn = lua.think(&sessions[0]).expect("think TeamThink");
    support::assert_ran_clean(&turn);
}

/// S13-35: Mode `OnStart()` must observe the entering mode from `GetActiveMode()`, not `0`.
#[test]
fn s13_35_lua_mode_on_start_observes_entering_active_mode() {
    let (_local, sessions) = support::local(&[Team::Radiant, Team::Dire]);

    let mut lua = support::sf_team();
    let mut bank = ModuleBank::new(Limits::DEFAULT);
    bank.prepare_workshop();
    lua.set_modules(bank).expect("setup: Workshop bindings");
    let source = r#"
        function GetDesire()
            return BOT_MODE_DESIRE_ABSOLUTE
        end
        function OnStart()
            local active = GetBot():GetActiveMode()
            assert(active == BOT_MODE_LANING,
                'OnStart() must observe the entering mode (BOT_MODE_LANING=' ..
                tostring(BOT_MODE_LANING) .. '), got ' .. tostring(active))
        end
        function Think() end
    "#;
    lua.add_script(
        SlotId(0),
        ScriptKind::Mode(1), // BOT_MODE_LANING = 1
        "mode_on_start_active",
        source.as_bytes(),
    )
    .expect("setup: mode script");

    let turn = lua.think(&sessions[0]).expect("think OnStart");
    support::assert_ran_clean(&turn);
}

// Keep unused imports clean if needed.
const _: (HeroId, ItemId) = (HeroId::SHADOW_FIEND, ItemId::IRON_BRANCH);
