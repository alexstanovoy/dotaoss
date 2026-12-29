use crate::support;

use dotaoss_bot_sdk::BotSession;
use dotaoss_client_sdk::IssuedOrder;
use dotaoss_lua::ScriptKind;
use dotaoss_proto::{
    AbilitySlot, Aim, Cheat, EffectId, EffectView, Fixed, HeroId, ItemId, Order, RuneKind, SlotId,
    Team,
};

fn castable(item: ItemId, charges: u8, rune: bool, mana: i32, expected: bool) {
    castable_with_cost(item, charges, rune, mana, None, expected);
}

fn castable_with_cost(
    item: ItemId,
    charges: u8,
    rune: bool,
    mana: i32,
    mana_cost: Option<i32>,
    expected: bool,
) {
    let session = session_with_view(|unit| {
        unit.mana = mana;
        let mut slot = unit.items[0].expect("catalogue item");
        slot.id = item;
        slot.aim = Some(Aim::Own);
        slot.charges = Some(charges);
        slot.set_cooldown_left(dotaoss_proto::Ticks::ZERO);
        slot.set_mute_left(dotaoss_proto::Ticks::ZERO);
        slot.set_mana_cost(mana_cost.unwrap_or(0));
        slot.rune = rune.then_some(RuneKind::Haste);
        slot.own.as_mut().expect("own item").rune_left =
            rune.then_some(dotaoss_proto::Ticks::new(100));
        unit.items[0] = Some(slot);
    });
    if let Some(cost) = mana_cost {
        let shown = session.own_hero().expect("own hero");
        assert_eq!(
            shown.items[0]
                .as_ref()
                .expect("scroll")
                .cooldown_left()
                .count(),
            0,
            "no shared startup cooldown"
        );
        assert_eq!(shown.mana, mana, "fixture shows a rounded fractional pool");
        assert_eq!(
            shown.items[0].as_ref().expect("scroll").mana_cost(),
            cost,
            "fixture must exercise a one-point cost"
        );
    }
    let source = format!(
        "function Think() assert(GetBot():GetItemInSlot(0):IsFullyCastable() == {expected}, 'castability contract') end"
    );
    assert_lua(&session, HeroId::SHADOW_FIEND, source.as_bytes());
}

#[test]
fn fully_castable_rejects_a_zero_charge_stick() {
    castable(ItemId::MAGIC_STICK, 0, false, 100, false);
}

#[test]
fn fully_castable_accepts_one_charge_and_a_stored_rune_without_charges() {
    castable(ItemId::MAGIC_STICK, 1, false, 100, true);
    castable(ItemId::BOTTLE, 0, true, 100, true);
}

#[test]
fn fully_castable_accepts_mango_at_full_mana_and_rejects_zero_max_mana() {
    // In Dota 7.42a, Enchanted Mango is usable at full mana when max_mana > 0, and rejected
    // when the receiver has no proven mana pool (max_mana == 0).
    let (_, sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let maximum = sessions[0].own_hero().expect("hero").max_mana;
    castable(ItemId::MANGO, 1, false, maximum, true);
    let session = session_with_view(|unit| {
        unit.mana = 0;
        unit.max_mana = 0;
        let mut mango = unit.items[0].expect("catalogue item");
        mango.id = ItemId::MANGO;
        mango.aim = Some(Aim::Own);
        mango.charges = Some(1);
        mango.set_cooldown_left(dotaoss_proto::Ticks::ZERO);
        mango.set_mute_left(dotaoss_proto::Ticks::ZERO);
        mango.set_mana_cost(0);
        unit.items[0] = Some(mango);
    });
    assert_lua(
        &session,
        HeroId::SHADOW_FIEND,
        br#"function Think() assert(not GetBot():GetItemInSlot(0):IsFullyCastable(), 'zero max mana') end"#,
    );
}

#[test]
fn fully_castable_does_not_prove_one_mana_from_a_rounded_fraction() {
    castable_with_cost(ItemId::TOWN_PORTAL_SCROLL, 1, false, 1, Some(1), false);
}

#[test]
fn fully_castable_keeps_a_ready_ability_available_when_hidden_control_is_unknown() {
    let (mut local, mut sessions) = support::local_with_modifiers(
        &[
            (Team::Radiant, HeroId::PUDGE),
            (Team::Dire, HeroId::SHADOW_FIEND),
        ],
        Vec::new(),
    );
    let learn = support::issue(
        &mut sessions[0],
        IssuedOrder::hero(Order::Learn {
            slot: AbilitySlot::of::<1>(),
        }),
    );
    support::step_accepted(&mut local, &mut sessions, &[&[learn], &[]]);
    assert_lua(&sessions[0], HeroId::PUDGE, br#"
        function Think()
            assert(GetBot():GetAbilityByName('pudge_rot'):IsFullyCastable(), 'unknown body control is not a permanent disable')
        end
    "#);
}

#[test]
fn fully_castable_rejects_illusion_abilities_and_copied_inventory() {
    let session = session_with_view(|unit| {
        unit.abilities[0].level = Some(1);
        unit.abilities[0].set_cooldown_left(dotaoss_proto::Ticks::ZERO);
        unit.abilities[0].set_mana_cost(Some(0));
        let mut stick = unit.items[0].expect("catalogue item");
        stick.id = ItemId::MAGIC_STICK;
        stick.aim = Some(Aim::Own);
        stick.charges = Some(1);
        stick.set_cooldown_left(dotaoss_proto::Ticks::ZERO);
        stick.set_mute_left(dotaoss_proto::Ticks::ZERO);
        stick.set_mana_cost(0);
        unit.items[0] = Some(stick);
        unit.effects.push(EffectView {
            effective_controls: 0,
            id: EffectId::ILLUSION,
            key: 0,
            time: Some(dotaoss_proto::CooldownView {
                left: dotaoss_proto::Ticks::new(1000),
                total: dotaoss_proto::Ticks::new(1000),
            }),
            stacks: None,
            caster: None,
            inflictor: None,
        });
    });
    assert_lua(&session, HeroId::SHADOW_FIEND, br#"
        function Think()
            local bot = GetBot()
            assert(not bot:GetAbilityByName('nevermore_shadowraze1'):IsFullyCastable(), 'illusion ability')
            assert(not bot:GetItemInSlot(0):IsFullyCastable(), 'copied inventory')
        end
    "#);
}

fn assert_lua(session: &BotSession, hero: HeroId, source: &[u8]) {
    let mut lua = crate::support::default_team(Team::Radiant, SlotId::of::<0>(), hero);
    lua.add_script(
        SlotId::of::<0>(),
        ScriptKind::Takeover,
        "castability",
        source,
    )
    .expect("script");
    let turn = lua.think(session).expect("think");
    support::assert_ran_clean(&turn);
}

fn session_with_view(mut change: impl FnMut(&mut dotaoss_proto::UnitView)) -> BotSession {
    let (mut local, mut sessions) =
        support::local_solo_mid_with_cheats(&[Team::Radiant, Team::Dire]);
    support::apply_cheats(
        &mut local,
        &mut sessions,
        0,
        &[Cheat::Item {
            item: ItemId::BLOOD_GRENADE,
        }],
    );
    let mut session = sessions.remove(0);
    let id = session.own_hero().expect("hero").id;
    let mut view = session.current().expect("view").clone();
    view.tick = view.tick.saturating_add(dotaoss_proto::Ticks::new(1));
    change(
        view.units
            .iter_mut()
            .find(|unit| unit.id == id)
            .expect("own body"),
    );
    support::ingest_tick(&mut session, view, Vec::new());
    session
}

#[test]
fn fully_castable_rejects_negative_mana_costs_from_a_server_view() {
    let session = session_with_view(|unit| {
        unit.abilities[0].level = Some(1);
        unit.abilities[0].set_cooldown_left(dotaoss_proto::Ticks::ZERO);
        unit.abilities[0].set_mana_cost(Some(-1));
        unit.items[0].as_mut().expect("grenade").set_mana_cost(-1);
    });
    assert_lua(
        &session,
        HeroId::SHADOW_FIEND,
        br#"
        function Think()
            assert(not GetBot():GetAbilityByName('nevermore_shadowraze1'):IsFullyCastable())
            assert(not GetBot():GetItemInSlot(0):IsFullyCastable())
        end
    "#,
    );
}

#[test]
fn fully_castable_respects_an_abilitys_cast_while_stunned_exception() {
    let session = session_with_view(|unit| {
        let ability = &mut unit.abilities[0];
        ability.id = dotaoss_proto::AbilityId(85);
        ability.level = Some(1);
        ability.set_cooldown_left(dotaoss_proto::Ticks::ZERO);
        ability.set_mana_cost(Some(0));
        unit.statuses.bits |= dotaoss_proto::StatusFlags::STUNNED;
    });
    assert_lua(
        &session,
        HeroId::SHADOW_FIEND,
        br#"
        function Think()
            assert(GetBot():GetAbilityByName('roshan_revengeroar'):IsFullyCastable())
        end
    "#,
    );
}

#[test]
fn available_damage_refuses_unproven_resources_and_disabled_casters() {
    for item in [false, true] {
        for state in 0..4 {
            let session = session_with_view(|unit| {
                unit.mana = if state == 0 { 1 } else { 100 };
                if state == 1 {
                    unit.statuses.bits |= dotaoss_proto::StatusFlags::STUNNED;
                }
                if state == 3 {
                    unit.effects.push(dotaoss_proto::EffectView {
                        effective_controls: 0,
                        id: dotaoss_proto::EffectId::ILLUSION,
                        key: 0,
                        time: Some(dotaoss_proto::CooldownView {
                            left: dotaoss_proto::Ticks::new(100),
                            total: dotaoss_proto::Ticks::new(100),
                        }),
                        stacks: None,
                        caster: None,
                        inflictor: None,
                    });
                }
                let cost = if state == 2 { -1 } else { 1 };
                for ability in &mut unit.abilities {
                    ability.level = Some(0);
                }
                if item {
                    let mut grenade = unit.items[0].expect("catalogue grenade");
                    grenade.id = ItemId::BLOOD_GRENADE;
                    grenade.aim = Some(dotaoss_proto::Aim::Point);
                    grenade.charges = Some(1);
                    grenade.set_cooldown_left(dotaoss_proto::Ticks::ZERO);
                    grenade.set_mute_left(dotaoss_proto::Ticks::ZERO);
                    grenade.set_mana_cost(cost);
                    unit.items[0] = Some(grenade);
                } else {
                    unit.items.fill(None);
                    unit.abilities[0].level = Some(1);
                    unit.abilities[0].set_cooldown_left(dotaoss_proto::Ticks::ZERO);
                    unit.abilities[0].set_mana_cost(Some(cost));
                }
            });
            assert_lua(
                &session,
                HeroId::SHADOW_FIEND,
                br#"
            function Think()
                local bot = GetBot()
                assert(bot:GetEstimatedDamageToTarget(true, bot, 2, DAMAGE_TYPE_MAGICAL) == 0)
                assert(bot:GetEstimatedDamageToTarget(false, bot, 2, DAMAGE_TYPE_MAGICAL) > 0)
            end
        "#,
            );
        }
    }
}

#[test]
fn available_damage_includes_passive_continuous_projections_even_when_the_caster_is_disabled() {
    use dotaoss_core::NeutralAbility;
    use dotaoss_proto::StatusFlags;
    // Envenomed Weapon level 2: 20 magical DPS for 2 seconds. No mitigation in this fixture.
    for disabled in [0, StatusFlags::STUNNED, StatusFlags::FEARED] {
        let session = session_with_view(|unit| {
            let mut ability = unit.abilities[0];
            ability.id = NeutralAbility::EnvenomedWeapon.id();
            ability.level = Some(2);
            ability.passive = true;
            ability.set_cooldown_left(dotaoss_proto::Ticks::ZERO);
            ability.set_mana_cost(Some(0));
            unit.abilities = vec![ability];
            unit.items.fill(None);
            unit.effects.clear();
            unit.hp = 50;
            unit.max_hp = 100;
            unit.mana = 0;
            unit.attack_damage = 0;
            unit.armor = Fixed::from_int(0);
            unit.magic_resist = Fixed::from_int(0);
            unit.statuses.bits = disabled;
        });
        let source = r#"
            function Think()
                local bot = GetBot()
                assert(bot:GetEstimatedDamageToTarget(false, bot, 2, 2) == 40, 'passive fixture projection')
                assert(bot:GetEstimatedDamageToTarget(true, bot, 2, 2) == 40, 'passive damage must not require cast readiness')
            end
        "#;
        assert_lua(&session, HeroId::SHADOW_FIEND, source.as_bytes());
    }
}

#[test]
fn available_damage_gates_active_petrify_on_caster_readiness() {
    use dotaoss_core::NeutralAbility;
    use dotaoss_proto::{Aim, StatusFlags};
    // Petrify level 1 is an active attack modifier: 100 physical DPS for 1.2 s below 90% HP.
    for (disabled, expected_available) in [
        (0, 120),
        (StatusFlags::STUNNED, 0),
        (StatusFlags::FEARED, 0),
    ] {
        let session = session_with_view(|unit| {
            let mut ability = unit.abilities[0];
            ability.id = NeutralAbility::Petrify.id();
            ability.level = Some(1);
            ability.passive = false;
            ability.aim = Aim::Unit;
            ability.set_cooldown_left(dotaoss_proto::Ticks::ZERO);
            ability.set_mana_cost(Some(0));
            unit.abilities = vec![ability];
            unit.items.fill(None);
            unit.effects.clear();
            unit.hp = 50;
            unit.max_hp = 100;
            unit.mana = 0;
            unit.attack_damage = 0;
            unit.armor = Fixed::from_int(0);
            unit.magic_resist = Fixed::from_int(0);
            unit.statuses.bits = disabled;
        });
        let source = format!(
            r#"
            function Think()
                local bot = GetBot()
                assert(bot:GetEstimatedDamageToTarget(false, bot, 2, 1) == 120, 'active Petrify projection')
                assert(bot:GetEstimatedDamageToTarget(true, bot, 2, 1) == {expected_available}, 'active Petrify readiness')
            end
        "#
        );
        assert_lua(&session, HeroId::SHADOW_FIEND, source.as_bytes());
    }
}

#[test]
fn available_damage_includes_a_ready_grenade_but_excludes_disables_and_missing_charges() {
    use dotaoss_proto::StatusFlags;
    for (disabled, charges, expected) in [
        (0, Some(1), 65),
        (StatusFlags::STUNNED, Some(1), 0),
        (StatusFlags::FEARED, Some(1), 0),
        (0, None, 0),
    ] {
        let session = session_with_view(|unit| {
            let mut grenade = unit.items[0].expect("grenade");
            grenade.charges = charges;
            grenade.set_cooldown_left(dotaoss_proto::Ticks::ZERO);
            grenade.set_mute_left(dotaoss_proto::Ticks::ZERO);
            grenade.set_mana_cost(0);
            unit.items.fill(None);
            unit.items[0] = Some(grenade);
            unit.abilities.clear();
            unit.effects.clear();
            unit.magic_resist = Fixed::from_int(0);
            unit.statuses.bits = disabled;
        });
        // At 2 seconds, the 0.2-second cast leaves one burn tick: 50 + 15 damage.
        let source = format!(
            r#"
            function Think()
                local bot = GetBot()
                assert(bot:GetEstimatedDamageToTarget(false, bot, 2, DAMAGE_TYPE_MAGICAL) == 65, 'grenade damage fixture')
                assert(bot:GetEstimatedDamageToTarget(true, bot, 2, DAMAGE_TYPE_MAGICAL) == {expected}, 'grenade availability')
                assert(bot:GetItemInSlot(0):IsFullyCastable() == {castable}, 'grenade readiness')
            end
        "#,
            castable = expected != 0
        );
        assert_lua(&session, HeroId::SHADOW_FIEND, source.as_bytes());
    }
}
