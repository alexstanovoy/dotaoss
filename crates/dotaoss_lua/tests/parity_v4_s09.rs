//! Lua binding parity witnesses for the Dota 7.42a build 6997 review (part 09).

mod support;

use dotaoss_client::IssuedOrder;
use dotaoss_lua::{GcStress, Limits, ModuleBank, ScriptKind};
use dotaoss_proto::{AbilitySlot, Cheat, HeroId, Kit, Order, SlotId, Target, Team};

#[test]
fn enemy_ability_cooldown_and_castability_are_unobserved_even_when_visible() {
    let (mut local, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
    {
        let world = local.world_mut();
        world.cheats = true;
        world.cheat(
            SlotId(0),
            None,
            Cheat::AllVision { on: true },
            &mut Vec::new(),
        );
    }
    let streams = local.step(&[&[], &[]]).expect("share vision");
    for (session, stream) in sessions.iter_mut().zip(streams) {
        support::fold(session, stream);
    }

    // Dire Shadow Fiend learns and casts Shadowraze (slot 0) onto cooldown.
    support::step_issued(
        &mut local,
        &mut sessions,
        1,
        &[IssuedOrder::hero(Order::Learn {
            slot: AbilitySlot(0),
        })],
    );
    support::step_issued(
        &mut local,
        &mut sessions,
        1,
        &[IssuedOrder::hero(Order::Cast {
            slot: AbilitySlot(0),
            target: Target::None,
        })],
    );
    support::advance_sessions(&mut local, &mut sessions, 25);

    let dire_cd = sessions[1].own_hero().expect("dire hero").abilities[0].cooldown_left;
    assert!(
        dire_cd > 0,
        "setup precondition: Dire's own slot 0 must be on cooldown, got {dire_cd}"
    );
    let radiant_seen_cd = sessions[0]
        .current()
        .expect("radiant view")
        .units
        .iter()
        .find(|u| u.team == Team::Dire && u.hero.is_some())
        .expect("visible dire hero")
        .abilities[0]
        .cooldown_left;
    assert_eq!(
        radiant_seen_cd, 0,
        "server redacts enemy ability cooldown to 0 on the wire"
    );

    // S09-45: Like enemy items, enemy hero abilities must reject cooldown/castability queries
    // with "cooldown is not observed" instead of returning fabricated 0.0 / true / false.
    let mut lua = support::default_team(Team::Radiant, SlotId(0), HeroId::SHADOW_FIEND);
    lua.set_gc_stress(GcStress::Full);
    lua.add_script(
        SlotId(0),
        ScriptKind::Takeover,
        "unobserved_enemy_ability_cooldown",
        br#"
        function Think()
            local enemy = GetUnitList(UNIT_LIST_ENEMY_HEROES)[1]
            assert(enemy, 'visible enemy hero must resolve')
            local spell = enemy:GetAbilityInSlot(0)
            assert(spell, 'enemy ability slot 0 must resolve')
            for _, name in ipairs({'GetCooldownTimeRemaining', 'IsCooldownReady', 'IsFullyCastable'}) do
                local ok, reason = pcall(spell[name], spell)
                assert(
                    not ok and string.find(tostring(reason), 'cooldown is not observed', 1, true),
                    'expected enemy ability ' .. name .. ' to raise "cooldown is not observed", got ok=' ..
                    tostring(ok) .. ' value=' .. tostring(reason)
                )
            end
        end
        "#,
    )
    .expect("script");
    let turn = lua.think(&sessions[0]).expect("think");
    support::assert_ran_clean(&turn);
}

#[test]
fn dead_hero_retained_statistics_keep_attribute_and_bounty_formulas_after_body_track_expires() {
    let (_, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let own = sessions[0].own_hero().expect("hero").id;

    let mut kit = None;
    support::advance(&mut sessions[0], |view| {
        let body = view
            .units
            .iter_mut()
            .find(|unit| unit.id == own)
            .expect("hero");
        kit = Some(Kit {
            abilities: body.abilities.clone(),
            items: body.items.clone(),
            town_portal: body.town_portal,
            sellable_slots: 0,
            reincarnating: false,
            neutral: None,
            max_hp: body.max_hp,
            max_mana: body.max_mana,
            recap: None,
        });
    });

    let mut lua = support::sf_team();
    let mut bank = ModuleBank::new(Limits::DEFAULT);
    bank.prepare_workshop();
    lua.set_modules(bank).expect("Workshop bindings");
    lua.add_script(
        SlotId(0),
        ScriptKind::Takeover,
        "dead_hero_facts_after_track_expiry",
        br#"
        local live_base_damage = nil
        local live_base_regen = nil
        local live_bounty_gold = nil
        local live_bounty_xp = nil
        function Think()
            local bot = GetBot()
            if live_base_damage == nil then
                live_base_damage = bot:GetBaseDamage()
                live_base_regen = bot:GetBaseHealthRegen()
                live_bounty_gold = bot:GetBountyGoldMin()
                live_bounty_xp = bot:GetBountyXP()
                assert(live_base_damage > 0 and live_bounty_gold > 0 and live_bounty_xp > 0,
                    'live hero must report positive base damage and hero bounty')
            else
                local dead_damage = bot:GetBaseDamage()
                local dead_regen = bot:GetBaseHealthRegen()
                local dead_gold = bot:GetBountyGoldMin()
                local dead_xp = bot:GetBountyXP()
                assert(math.abs(dead_damage - live_base_damage) < 1e-6,
                    'expected dead hero GetBaseDamage=' .. tostring(live_base_damage) .. ', got ' .. tostring(dead_damage))
                assert(math.abs(dead_regen - live_base_regen) < 1e-6,
                    'expected dead hero GetBaseHealthRegen=' .. tostring(live_base_regen) .. ', got ' .. tostring(dead_regen))
                assert(dead_gold == live_bounty_gold,
                    'expected dead hero GetBountyGoldMin=' .. tostring(live_bounty_gold) .. ', got ' .. tostring(dead_gold))
                assert(dead_xp == live_bounty_xp,
                    'expected dead hero GetBountyXP=' .. tostring(live_bounty_xp) .. ', got ' .. tostring(dead_xp))
            end
        end
        "#,
    )
    .expect("script");

    let live_turn = lua.think(&sessions[0]).expect("live frame");
    support::assert_ran_clean(&live_turn);

    // Expire the dead hero's body track (>480 ticks) while retaining PlayerView.statistics.
    let mut view = sessions[0].current().expect("view").clone();
    view.tick += 481;
    view.players[0].deaths = 1;
    view.players[0].respawn_left = 600;
    view.players[0].kit = kit;
    view.units.retain(|unit| unit.id != own);
    view.aggro.clear();
    support::ingest_tick(&mut sessions[0], view, Vec::new());
    assert!(
        sessions[0].entity(own).is_none(),
        "setup precondition: body track must be expired"
    );

    // S09-46: unit_facts::number must keep using hero attributes and hero bounty formulas
    // when statistics_of falls back to PlayerView.statistics for a dead teammate hero.
    let dead_turn = lua.think(&sessions[0]).expect("dead frame");
    support::assert_ran_clean(&dead_turn);
}
