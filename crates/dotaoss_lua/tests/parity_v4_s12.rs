//! Dota bot API parity witnesses for part 12 (`dotaoss_lua`).

mod support;

use dotaoss_client::IssuedOrder;
use dotaoss_lua::{Limits, ModuleBank, ScriptKind};
use dotaoss_proto::{
    AbilityId, AbilitySlot, Cheat, HeroId, ItemId, Order, SlotId, Target, Team, Vec2,
};

#[test]
fn ward_dispenser_get_secondary_charges_reports_inactive_ward_count() {
    let (mut local, mut sessions) =
        support::local_solo_mid_with_cheats(&[Team::Radiant, Team::Dire]);
    support::step_issued(
        &mut local,
        &mut sessions,
        0,
        &[
            IssuedOrder::hero(Order::Cheat {
                cheat: Cheat::Item {
                    item: ItemId::OBSERVER_WARD,
                },
            }),
            IssuedOrder::hero(Order::Cheat {
                cheat: Cheat::Item {
                    item: ItemId::SENTRY_WARD,
                },
            }),
            IssuedOrder::hero(Order::Cheat {
                cheat: Cheat::Item {
                    item: ItemId::SENTRY_WARD,
                },
            }),
        ],
    );

    let session = &sessions[0];
    let view = session.current().expect("snapshot");
    let hero_id = view.players[0].unit.expect("hero unit");
    let hero = view.unit(hero_id).expect("hero view");
    let dispenser = hero
        .items
        .iter()
        .flatten()
        .find(|item| item.id == ItemId::WARD_DISPENSER)
        .expect("fixture: Observer + Sentries combine into Ward Dispenser");
    let counts = dispenser
        .dispenser
        .expect("fixture: Ward Dispenser exposes DispenserView");
    let expected_secondary = if counts.sentry_active {
        counts.observers
    } else {
        counts.sentries
    };
    assert!(
        expected_secondary > 0,
        "fixture: inactive ward count must be nonzero, got {counts:?}"
    );

    let mut lua = support::sf_team();
    let mut bank = ModuleBank::new(Limits::DEFAULT);
    bank.prepare_workshop();
    lua.set_modules(bank).expect("Workshop bindings");

    let source = format!(
        r#"
        function Think()
            local bot = GetBot()
            local slot = bot:FindItemSlot('item_ward_dispenser')
            assert(slot >= 0, 'fixture: Ward Dispenser must be in inventory')
            local ward = bot:GetItemInSlot(slot)
            assert(ward ~= nil, 'fixture: Ward Dispenser handle must resolve')
            local secondary = ward:GetSecondaryCharges()
            assert(secondary == {expected_secondary},
                'expected Ward Dispenser GetSecondaryCharges() == {expected_secondary}, got ' .. tostring(secondary))
        end
        "#
    );
    lua.add_script(
        SlotId(0),
        ScriptKind::Takeover,
        "ward_dispenser_secondary_charges",
        source.as_bytes(),
    )
    .expect("script");
    let turn = lua.think(session).expect("think");
    support::assert_ran_clean(&turn);
}

#[test]
fn rubick_stolen_spell_reports_is_stolen_true() {
    let (mut local, mut sessions) = support::local_for_heroes_with_cheats(&[
        (Team::Radiant, HeroId::RUBICK),
        (Team::Dire, HeroId::CRYSTAL_MAIDEN),
    ]);
    let west = support::OPEN_MID;
    let east = support::OPEN_MID + Vec2::from_ints(250, 0);

    support::step_issued(
        &mut local,
        &mut sessions,
        0,
        &[
            IssuedOrder::hero(Order::Cheat {
                cheat: Cheat::AllVision { on: true },
            }),
            IssuedOrder::hero(Order::Cheat {
                cheat: Cheat::Levels { count: 17 },
            }),
            IssuedOrder::hero(Order::Cheat {
                cheat: Cheat::MaxAbilities,
            }),
            IssuedOrder::hero(Order::Cheat {
                cheat: Cheat::Teleport { at: west },
            }),
        ],
    );
    support::step_issued(
        &mut local,
        &mut sessions,
        1,
        &[
            IssuedOrder::hero(Order::Cheat {
                cheat: Cheat::Levels { count: 17 },
            }),
            IssuedOrder::hero(Order::Cheat {
                cheat: Cheat::MaxAbilities,
            }),
            IssuedOrder::hero(Order::Cheat {
                cheat: Cheat::Teleport { at: east },
            }),
        ],
    );

    // Crystal Maiden casts Crystal Nova so Rubick can steal it.
    let cm_view = sessions[1].current().expect("cm snapshot");
    let cm_id = cm_view.players[1].unit.expect("cm unit");
    let nova_slot = cm_view
        .unit(cm_id)
        .expect("cm")
        .abilities
        .iter()
        .position(|ab| ab.id == AbilityId::CRYSTAL_NOVA)
        .expect("fixture: Crystal Nova slot");
    support::step_issued(
        &mut local,
        &mut sessions,
        1,
        &[IssuedOrder::hero(Order::Cast {
            slot: AbilitySlot(nova_slot as u8),
            target: Target::Pos(west),
        })],
    );
    for _ in 0..15 {
        support::step_issued(&mut local, &mut sessions, 0, &[]);
    }

    // Rubick casts Spell Steal on Crystal Maiden.
    let rubick_view = sessions[0].current().expect("rubick snapshot");
    let rubick_id = rubick_view.players[0].unit.expect("rubick unit");
    let steal_slot = rubick_view
        .unit(rubick_id)
        .expect("rubick")
        .abilities
        .iter()
        .position(|ab| ab.id == AbilityId::SPELL_STEAL)
        .expect("fixture: Spell Steal slot");
    let cm_seen = rubick_view
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::CRYSTAL_MAIDEN))
        .expect("fixture: CM visible to Rubick")
        .id;
    support::step_issued(
        &mut local,
        &mut sessions,
        0,
        &[IssuedOrder::hero(Order::Cast {
            slot: AbilitySlot(steal_slot as u8),
            target: Target::Unit(cm_seen),
        })],
    );
    for _ in 0..30 {
        support::step_issued(&mut local, &mut sessions, 0, &[]);
    }

    let session = &sessions[0];
    let has_stolen = session
        .current()
        .expect("snapshot")
        .unit(rubick_id)
        .expect("rubick")
        .abilities
        .iter()
        .any(|ab| ab.id == AbilityId::CRYSTAL_NOVA);
    assert!(
        has_stolen,
        "fixture: Rubick must now hold stolen Crystal Nova"
    );

    let mut lua = support::default_team(Team::Radiant, SlotId(0), HeroId::RUBICK);
    let mut bank = ModuleBank::new(Limits::DEFAULT);
    bank.prepare_workshop();
    lua.set_modules(bank).expect("Workshop bindings");
    let source = r#"
        function Think()
            local bot = GetBot()
            local stolen = bot:GetAbilityByName('crystal_maiden_crystal_nova')
            assert(stolen ~= nil, 'fixture: stolen Crystal Nova handle must resolve')
            assert(stolen:IsStolen() == true,
                'expected stolen Crystal Nova IsStolen() == true, got ' .. tostring(stolen:IsStolen()))
        end
    "#;
    lua.add_script(
        SlotId(0),
        ScriptKind::Takeover,
        "rubick_is_stolen",
        source.as_bytes(),
    )
    .expect("script");
    let turn = lua.think(session).expect("think");
    support::assert_ran_clean(&turn);
}
