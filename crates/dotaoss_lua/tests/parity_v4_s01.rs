//! Dota Lua bot API regressions exercised with real local-match streams.

mod support;

use dotaoss_client::IssuedOrder;
use dotaoss_lua::{Limits, ModuleBank, ScriptKind};
use dotaoss_proto::{
    AbilityId, AbilitySlot, Cheat, HeroId, Inflictor, Order, SlotId, Target, Team, Vec2,
};

/// Dota bot API / `dotaoss_lua` contract: `GetLinearProjectiles()` must expose the projectile's actual
/// travel velocity vector and collision radius (e.g. Mirana Sacred Arrow speed 900, radius 115),
/// not hardcoded zero velocity `(0, 0, 0)` and constant radius `100`.
#[test]
fn get_linear_projectiles_reports_nonzero_velocity_and_actual_radius_for_sacred_arrow() {
    let (mut local, mut sessions) = support::local_with_modifiers(
        &[(Team::Radiant, HeroId::MIRANA), (Team::Dire, HeroId::AXE)],
        Vec::new(),
    );
    {
        let world = local.world_mut();
        world.cheats = true;
        world.cheat(SlotId(0), None, Cheat::StartGame, &mut Vec::new());
        world.cheat(
            SlotId(0),
            None,
            Cheat::AllVision { on: true },
            &mut Vec::new(),
        );
        let mirana = world.seats[0].unit.expect("fixture: Mirana");
        let axe = world.seats[1].unit.expect("fixture: Axe");
        world.transform.get_mut(mirana).expect("fixture: pos").pos = support::OPEN_MID;
        world.transform.get_mut(axe).expect("fixture: pos").pos =
            support::OPEN_MID + Vec2::from_ints(0, 600);
        world.forget_walk(mirana);
        world.forget_walk(axe);
        world.settle();
    }
    let step = |local: &mut dotaoss_server::local::LocalMatch,
                sessions: &mut [dotaoss_client::ClientSession],
                orders: &[&[dotaoss_proto::OutgoingOrder]]| {
        let streams = local.step(orders).expect("fixture: step");
        for (session, stream) in sessions.iter_mut().zip(streams) {
            support::fold(session, stream);
        }
    };
    step(&mut local, &mut sessions, &[&[], &[]]);

    // Learn Sacred Arrow and fire it due east (+X).
    let arrow_slot = sessions[0]
        .current()
        .expect("fixture: view")
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::MIRANA))
        .expect("fixture: Mirana in view")
        .abilities
        .iter()
        .position(|ab| ab.id == AbilityId::SACRED_ARROW)
        .expect("fixture: Sacred Arrow slot");
    let learn = sessions[0]
        .issue(IssuedOrder::hero(Order::Learn {
            slot: AbilitySlot(u8::try_from(arrow_slot).expect("fixture: ability slot")),
        }))
        .expect("fixture: learn order");
    step(&mut local, &mut sessions, &[&[learn], &[]]);

    let cast = sessions[0]
        .issue(IssuedOrder::hero(Order::Cast {
            slot: AbilitySlot(u8::try_from(arrow_slot).expect("fixture: ability slot")),
            target: Target::Pos(support::OPEN_MID + Vec2::from_ints(1200, 0)),
        }))
        .expect("fixture: cast order");
    step(&mut local, &mut sessions, &[&[cast], &[]]);

    let mut found_arrow = false;
    for _ in 0..30 {
        if sessions[0]
            .current()
            .expect("fixture: view")
            .projectiles
            .iter()
            .any(|p| !p.homing && p.inflictor == Some(Inflictor::Ability(AbilityId::SACRED_ARROW)))
        {
            found_arrow = true;
            break;
        }
        step(&mut local, &mut sessions, &[&[], &[]]);
    }
    assert!(
        found_arrow,
        "fixture: Mirana Sacred Arrow must be active as a linear projectile"
    );

    let mut lua = support::default_team(Team::Radiant, SlotId(0), HeroId::MIRANA);
    let mut bank = ModuleBank::new(Limits::DEFAULT);
    bank.prepare_workshop();
    lua.set_modules(bank).expect("fixture: workshop bindings");
    lua.add_script(
        SlotId(0),
        ScriptKind::Takeover,
        "sacred_arrow_velocity",
        br#"
        function Think()
            local list = GetLinearProjectiles()
            local arrow = nil
            for _, pr in ipairs(list) do
                if pr.ability ~= nil and pr.ability:GetName() == "mirana_arrow" then
                    arrow = pr
                    break
                end
            end
            assert(arrow ~= nil, "fixture: mirana_arrow must appear in GetLinearProjectiles()")
            assert(
                math.abs(arrow.velocity.x - 900.0) < 1e-3 and math.abs(arrow.velocity.y) < 1e-3
                    and math.abs(arrow.radius - 115.0) < 1e-6,
                string.format(
                    "expected mirana_arrow velocity == (900, 0) and radius == 115, got velocity=(%.1f, %.1f) radius=%.1f",
                    arrow.velocity.x, arrow.velocity.y, arrow.radius
                )
            )
        end
        "#,
    )
    .expect("fixture: add script");

    let turn = lua.think(&sessions[0]).expect("fixture: lua think");
    support::assert_ran_clean(&turn);
}
