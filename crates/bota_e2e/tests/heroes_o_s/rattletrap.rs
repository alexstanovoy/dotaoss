//! Clockwerk (`npc_dota_hero_rattletrap`) Dota 7.42 behavioral E2E tests.

use bota_proto::{
    AbilityId as Ab, ControlKind, DraftedKit, EffectId as Ef, Fixed, HeroId, Inflictor, SlotId,
    StatusFlags, Team, UnitKind, Vec2,
};
use bota_testkit::{ScenarioBuilder, SeatSpec, ms, secs};

const HOME: Vec2 = Vec2::from_ints(8000, 5200);

#[test]
fn clockwerk_spawn_stats_armor_power_innate_and_chainmail_consumption() {
    let (s1, [cw1, _]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::RATTLETRAP).at(HOME),
            SeatSpec::dire(HeroId::PUDGE).at(HOME + Vec2::from_ints(400, 0)),
        ])
        .build();
    let v1 = s1.view(cw1);
    assert_eq!(v1.attributes.strength, Fixed::from_int(26));
    assert_eq!(v1.attributes.agility, Fixed::from_int(13));
    assert_eq!(v1.attributes.intelligence, Fixed::from_int(18));
    assert_eq!(v1.move_speed, Fixed::from_int(310));
    assert_eq!(v1.ability_level(Ab::ARMOR_POWER), Some(1));

    let (mut s, [cw, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::RATTLETRAP)
                .at(HOME)
                .level(7)
                .learn(Ab::BATTERY_ASSAULT, 4),
            SeatSpec::dire(HeroId::PUDGE)
                .at(HOME + Vec2::from_ints(200, 0))
                .level(15),
        ])
        .build();
    s.hero(cw).control(cw, ControlKind::Disarm, secs(20.0));
    s.hero(foe).control(foe, ControlKind::Disarm, secs(20.0));
    let armor0 = s.view(cw).armor;
    s.hero(cw).item("item_chainmail");
    let m_base = s.checkpoint();
    s.hero(cw).cast(Ab::BATTERY_ASSAULT);
    s.wait_until(secs(1.0), "base Battery Assault pulse", |s| {
        s.events_for(foe)
            .since(m_base)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::BATTERY_ASSAULT))
            .any()
    });
    let base_dmg = s
        .events_for(foe)
        .since(m_base)
        .damaged(foe)
        .by(Inflictor::Ability(Ab::BATTERY_ASSAULT))
        .amounts()[0];

    // Consume Chainmail -> +4 permanent armor, higher Armor Power damage.
    s.hero(cw).use_item_on("item_chainmail", cw).until_cast();
    s.advance(ms(100));
    assert!(!s.view(cw).has_item("item_chainmail"));
    assert_eq!(s.view(cw).armor, armor0 + Fixed::from_int(4));
    assert!(s.view(cw).has_effect(Ef::ARMOR_POWER_CHAINMAIL));

    // Break disables Armor Power -> Battery Assault deals less damage while broken.
    s.apply_pure_break(cw);
    let m_brk = s.checkpoint();
    s.wait_until(secs(1.5), "broken Battery Assault pulse", |s| {
        s.events_for(foe)
            .since(m_brk)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::BATTERY_ASSAULT))
            .any()
    });
    let broken_dmg = s
        .events_for(foe)
        .since(m_brk)
        .damaged(foe)
        .by(Inflictor::Ability(Ab::BATTERY_ASSAULT))
        .amounts()[0];
    assert!(
        broken_dmg < base_dmg,
        "Break disables Armor Power damage amp ({broken_dmg} < {base_dmg})"
    );

    // Consumed Chainmail persists through death and clears on ResetHero.
    s.hero(cw).suicide();
    s.advance(ms(100));
    s.hero(cw).respawn();
    s.advance(ms(50));
    assert!(s.view(cw).has_effect(Ef::ARMOR_POWER_CHAINMAIL));
    s.hero(cw).reset_hero();
    s.advance(ms(100));
    assert!(!s.view(cw).has_effect(Ef::ARMOR_POWER_CHAINMAIL));
}

#[test]
fn battery_assault_periodic_damage_and_bkb_and_hookshot_pierces_bkb() {
    let (mut s, [cw, foe, bkb_foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::RATTLETRAP)
                .at(HOME)
                .level(18)
                .learn(Ab::BATTERY_ASSAULT, 4)
                .learn(Ab::HOOKSHOT, 3),
            SeatSpec::dire(HeroId::PUDGE)
                .at(HOME + Vec2::from_ints(200, 0))
                .level(15),
            SeatSpec::dire(HeroId::SVEN)
                .at(HOME + Vec2::from_ints(150, 0))
                .level(15)
                .item("item_black_king_bar"),
        ])
        .build();
    for seat in [cw, foe, bkb_foe] {
        s.hero(seat).control(seat, ControlKind::Disarm, secs(15.0));
    }
    s.hero(bkb_foe).use_item("item_black_king_bar").until_cast();
    let m0 = s.checkpoint();
    s.hero(cw).cast(Ab::BATTERY_ASSAULT);
    s.advance(secs(1.6));
    assert!(s.view(cw).has_effect(Ef::BATTERY_ASSAULT));
    let normal_hits = s
        .events_for(foe)
        .since(m0)
        .damaged(foe)
        .by(Inflictor::Ability(Ab::BATTERY_ASSAULT))
        .amounts();
    let bkb_hits = s
        .events_for(bkb_foe)
        .since(m0)
        .damaged(bkb_foe)
        .by(Inflictor::Ability(Ab::BATTERY_ASSAULT))
        .amounts();
    assert!(!normal_hits.is_empty());
    assert!(!bkb_hits.is_empty());
    assert!(
        bkb_hits[0] < normal_hits[0],
        "BKB reduces Battery Assault damage via +60% MR ({} vs {})",
        bkb_hits[0],
        normal_hits[0]
    );
    assert!(
        !s.view(bkb_foe).is_stunned(),
        "Battery Assault ministun suppressed by BKB"
    );

    // 2. Hookshot latches, pulls Clockwerk, and pierces BKB stun.
    s.hero(foe).at(HOME + Vec2::from_ints(-2000, 0));
    s.hero(bkb_foe).at(HOME + Vec2::from_ints(1200, 0)).stop();
    let target_pos = s.view(bkb_foe).pos;
    let m_hs = s.checkpoint();
    s.hero(cw).cast_on(Ab::HOOKSHOT, target_pos).until_cast();
    s.wait_until(secs(2.0), "Hookshot latches and stuns BKB enemy", |s| {
        s.view(bkb_foe).is_stunned() && s.view(cw).pos.within(target_pos, Fixed::from_int(200))
    });
    assert!(
        s.events_for(bkb_foe)
            .since(m_hs)
            .damaged(bkb_foe)
            .by(Inflictor::Ability(Ab::HOOKSHOT))
            .any(),
        "Hookshot damages BKB enemy"
    );
}

#[test]
fn power_cogs_spawns_eight_cogs_shocks_outside_and_owner_kick_or_sink() {
    let (mut s, [cw, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::RATTLETRAP)
                .at(HOME)
                .level(7)
                .learn(Ab::POWER_COGS, 4),
            SeatSpec::dire(HeroId::PUDGE)
                .at(HOME + Vec2::from_ints(260, 0))
                .level(15),
        ])
        .build();
    s.hero(foe).control(foe, ControlKind::Disarm, secs(15.0));
    let hp0 = s.view(foe).hp;
    let mp0 = s.view(foe).mana;
    let pos0 = s.view(foe).pos;

    s.hero(cw).cast(Ab::POWER_COGS).until_cast();
    s.advance(ms(400));
    let cogs: Vec<_> = s
        .view_of(cw)
        .units()
        .filter(|u| u.team == Team::Radiant && u.kind == UnitKind::WardCombat)
        .map(|u| (u.id, u.pos))
        .collect();
    assert_eq!(cogs.len(), 8, "Power Cogs spawns 8 cogs");
    assert!(
        s.view(foe).hp < hp0,
        "outside enemy near cog takes shock damage"
    );
    assert!(s.view(foe).mana < mp0, "cog shock burns mana");
    assert_ne!(s.view(foe).pos, pos0, "cog shock knocks back foe");

    let &(east_id, east_pos) = cogs.iter().max_by_key(|(_, pos)| pos.x).expect("east cog");
    let &(west_id, west_pos) = cogs.iter().min_by_key(|(_, pos)| pos.x).expect("west cog");
    let east_hp0 = s.view_of(cw).unit(east_id).expect("east cog").hp;
    s.hero(cw).attack(east_id);
    s.wait_until(secs(1.5), "owner attack kicks cog east", |s| {
        s.view_of(cw)
            .unit(east_id)
            .is_some_and(|u| u.pos.x > east_pos.x)
    });
    assert_eq!(
        s.view_of(cw).unit(east_id).expect("east cog").hp,
        east_hp0,
        "kicked cog keeps full HP"
    );
    s.hero(cw).move_to(west_pos - Vec2::from_ints(120, 0));
    s.wait_until(secs(2.5), "Clockwerk walks freely past his own cog", |s| {
        s.view(cw).pos.x < west_pos.x
    });
    assert!(
        s.view_of(cw).unit(west_id).is_some(),
        "sunk own cog stays alive"
    );
}

#[test]
fn rocket_flare_l25_charges_overclocking_staggered_true_sight_and_jetpack_toggle() {
    let (mut s, [cw, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(false)
        .seats([
            SeatSpec::radiant(HeroId::RATTLETRAP)
                .at(HOME)
                .level(25)
                .learn(Ab::BATTERY_ASSAULT, 4)
                .learn(Ab::POWER_COGS, 4)
                .learn(Ab::ROCKET_FLARE, 4)
                .learn(Ab::HOOKSHOT, 3)
                .scepter()
                .shard()
                .talent("special_bonus_unique_clockwerk_4")
                .talent("special_bonus_unique_clockwerk_rocket_flare_charges"),
            SeatSpec::dire(HeroId::RIKI)
                .at(HOME + Vec2::from_ints(1200, 0))
                .level(18)
                .learn(Ab::CLOAK_AND_DAGGER, 3),
        ])
        .build();
    let foe_pos = HOME + Vec2::from_ints(1200, 0);
    s.wait_until(secs(4.5), "enemy Riki fades invisible", |s| {
        s.view(foe).is_invisible()
    });
    assert!(
        s.view_of(cw).units().all(|u| u.hero != Some(HeroId::RIKI)),
        "invisible enemy hidden before flare"
    );

    let armor0 = s.view(cw).armor;
    s.hero(cw).cast(Ab::BATTERY_ASSAULT);
    s.advance(ms(150));
    let ba_cd0 = s.view(cw).ability_cooldown_remaining(Ab::BATTERY_ASSAULT);
    assert!(ba_cd0 > secs(17.0));
    s.hero(cw)
        .cast(Ab::OVERCLOCKING)
        .until_effect(cw, Ef::OVERCLOCKING);
    assert!(
        s.view(cw).ability_cooldown_remaining(Ab::BATTERY_ASSAULT) > secs(16.0),
        "Overclocking leaves running cooldown alone"
    );
    assert_eq!(
        s.view(cw).armor,
        armor0,
        "Overclocking bonus armor requires nearby cogs"
    );
    s.hero(cw).cast(Ab::POWER_COGS).until_cast();
    s.advance(ms(250));
    assert!(
        s.view(cw).armor > armor0,
        "Overclocking grants bonus armor near own cogs"
    );

    let m_rf = s.checkpoint();
    s.hero(cw).cast_on(Ab::ROCKET_FLARE, foe_pos).until_cast();
    s.wait_until(
        secs(2.5),
        "Overclocked Rocket Flare hits foe and reveals invis",
        |s| {
            s.events_for(foe).since(m_rf).damaged(foe).any()
                && s.view_of(cw).units().any(|u| u.hero == Some(HeroId::RIKI))
        },
    );
    s.advance(secs(0.6));
    assert_eq!(
        s.view(cw).ability_cooldown_remaining(Ab::ROCKET_FLARE),
        ms(0),
        "L25 +3 charges leaves Rocket Flare ready"
    );

    // 2. Jetpack flight toggle off/on + ResetHero teardown.
    s.hero(cw).cast(Ab::JETPACK).until_effect(cw, Ef::JETPACK);
    assert!(s.view(cw).has_status(StatusFlags::DISARMED));
    s.hero(cw).cast(Ab::JETPACK_TOGGLE);
    s.advance(ms(100));
    assert!(s.view(cw).has_effect(Ef::JETPACK));
    assert!(
        !s.view(cw).has_status(StatusFlags::DISARMED),
        "toggling Jetpack off removes disarm"
    );
    s.advance(secs(1.1));
    s.hero(cw).cast(Ab::JETPACK_TOGGLE);
    s.advance(ms(100));
    assert!(
        s.view(cw).has_status(StatusFlags::DISARMED),
        "toggling Jetpack back on restores flight and disarm"
    );
    s.hero(cw).reset_hero();
    s.advance(ms(100));
    assert!(!s.view(cw).has_effect(Ef::JETPACK));
    assert!(!s.view(cw).has_effect(Ef::OVERCLOCKING));
}

#[test]
fn overclocking_recovery_debuff_survives_strong_dispel_and_draft_kits() {
    // 1. Overclocking recovery debuff slows MS/AS and survives Strong Dispel (Aphotic Shield).
    let (mut s, [cw, ally, _foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::RATTLETRAP).at(HOME).scepter(),
            SeatSpec::radiant(HeroId::ABADDON)
                .at(HOME + Vec2::from_ints(150, 0))
                .level(3)
                .learn(Ab::APHOTIC_SHIELD, 1),
            SeatSpec::dire(HeroId::PUDGE).at(HOME + Vec2::from_ints(1500, 0)),
        ])
        .build();
    let ms0 = s.view(cw).move_speed;
    let as0 = s.view(cw).attack_speed;
    s.hero(cw)
        .cast(Ab::OVERCLOCKING)
        .until_effect(cw, Ef::OVERCLOCKING);
    s.wait_until(
        secs(22.0),
        "Overclocking transitions to recovery debuff",
        |s| s.view(cw).has_effect(Ef::OVERCLOCKING_DEBUFF),
    );
    assert!(s.view(cw).move_speed < ms0);
    assert!(s.view(cw).attack_speed < as0);
    assert!(!s.view(cw).is_stunned());
    s.hero(ally).cast_on(Ab::APHOTIC_SHIELD, cw).until_cast();
    s.advance(ms(100));
    assert!(
        s.view(cw).has_effect(Ef::OVERCLOCKING_DEBUFF),
        "Overclocking recovery debuff survives Strong Dispel"
    );

    // 2. Ability Draft: Sven with Hookshot + Scepter + Shard fits Overclocking & Jetpack in 8 slots.
    let (mut sd, [sven, _fd]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .ability_draft(vec![
            DraftedKit::from_picks(
                SlotId(0),
                [Ab::RAZE_NEAR, Ab::EARTH_SPIKE, Ab::HEX],
                Ab::HOOKSHOT,
            ),
            DraftedKit::from_picks(
                SlotId(1),
                [Ab::MEAT_HOOK, Ab::ROT, Ab::MEAT_SHIELD],
                Ab::DISMEMBER,
            ),
        ])
        .seats([
            SeatSpec::radiant(HeroId::SVEN)
                .at(HOME)
                .level(30)
                .scepter()
                .shard(),
            SeatSpec::dire(HeroId::PUDGE).at(HOME + Vec2::from_ints(1500, 0)),
        ])
        .build();
    assert_eq!(
        sd.view(sven).abilities.len(),
        bota_proto::game_limits::MAX_ABILITY_SLOTS
    );
    assert!(sd.view(sven).try_ability(Ab::OVERCLOCKING).is_some());
    assert!(sd.view(sven).try_ability(Ab::JETPACK).is_some());
    sd.hero(sven)
        .cast(Ab::OVERCLOCKING)
        .until_effect(sven, Ef::OVERCLOCKING);
    sd.hero(sven)
        .cast(Ab::JETPACK)
        .until_effect(sven, Ef::JETPACK);
    sd.hero(sven).cast(Ab::JETPACK_TOGGLE);
    sd.advance(ms(100));
    assert!(!sd.view(sven).has_status(StatusFlags::DISARMED));

    // 3. Drafted Meepo clone eats main's Chainmail once; drafted Tempest Double cannot eat copied Chainmail.
    let (mut sm, [cw_m, _fm]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .ability_draft(vec![
            DraftedKit::from_picks(
                SlotId(0),
                [Ab::BATTERY_ASSAULT, Ab::POWER_COGS, Ab::ROCKET_FLARE],
                Ab::DIVIDED_WE_STAND,
            ),
            DraftedKit::from_picks(
                SlotId(1),
                [Ab::MEAT_HOOK, Ab::ROT, Ab::MEAT_SHIELD],
                Ab::DISMEMBER,
            ),
        ])
        .seats([
            SeatSpec::radiant(HeroId::RATTLETRAP)
                .at(HOME)
                .level(6)
                .learn(Ab::DIVIDED_WE_STAND, 1),
            SeatSpec::dire(HeroId::PUDGE).at(HOME + Vec2::from_ints(1500, 0)),
        ])
        .build();
    sm.advance(ms(100));
    let clone_id = sm
        .view_of(cw_m)
        .units()
        .find(|u| {
            u.team == Team::Radiant
                && u.hero == Some(HeroId::RATTLETRAP)
                && u.id != sm.view(cw_m).id
        })
        .expect("drafted Meepo clone")
        .id;
    let clone = sm.unit_handle(cw_m, clone_id);
    let clone_arm0 = sm.unit_view(clone).armor;
    sm.hero(cw_m).item("item_chainmail");
    sm.advance(ms(50));
    sm.unit(clone)
        .use_item_on("item_chainmail", clone)
        .until_cast();
    sm.advance(ms(100));
    assert_eq!(sm.unit_view(clone).armor, clone_arm0 + Fixed::from_int(4));
    assert!(
        !sm.view(cw_m).has_item("item_chainmail"),
        "main loses Chainmail"
    );
    assert!(
        !sm.unit_view(clone).has_item("item_chainmail"),
        "clone mirror loses Chainmail too"
    );

    let (mut st, [cw_t, _ft]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .ability_draft(vec![
            DraftedKit::from_picks(
                SlotId(0),
                [Ab::BATTERY_ASSAULT, Ab::POWER_COGS, Ab::ROCKET_FLARE],
                Ab::TEMPEST_DOUBLE,
            ),
            DraftedKit::from_picks(
                SlotId(1),
                [Ab::MEAT_HOOK, Ab::ROT, Ab::MEAT_SHIELD],
                Ab::DISMEMBER,
            ),
        ])
        .seats([
            SeatSpec::radiant(HeroId::RATTLETRAP)
                .at(HOME)
                .level(6)
                .learn(Ab::TEMPEST_DOUBLE, 1)
                .item("item_chainmail"),
            SeatSpec::dire(HeroId::PUDGE).at(HOME + Vec2::from_ints(1500, 0)),
        ])
        .build();
    st.hero(cw_t)
        .cast_on(Ab::TEMPEST_DOUBLE, HOME + Vec2::from_ints(200, 0))
        .until_cast();
    st.wait_until(secs(2.0), "Tempest Double spawns", |s| {
        s.view_of(cw_t).units().any(|u| {
            u.team == Team::Radiant && u.hero == Some(HeroId::RATTLETRAP) && u.id != s.view(cw_t).id
        })
    });
    let dbl_id = st
        .view_of(cw_t)
        .units()
        .find(|u| {
            u.team == Team::Radiant
                && u.hero == Some(HeroId::RATTLETRAP)
                && u.id != st.view(cw_t).id
        })
        .expect("Tempest Double")
        .id;
    let dbl = st.unit_handle(cw_t, dbl_id);
    assert!(st.unit_view(dbl).has_item("item_chainmail"));
    let dbl_arm0 = st.unit_view(dbl).armor;
    st.unit(dbl)
        .try_use_item_on("item_chainmail", dbl)
        .expect_any_rejected();
    assert_eq!(st.unit_view(dbl).armor, dbl_arm0);
    assert!(
        st.view(cw_t).has_item("item_chainmail"),
        "main keeps its Chainmail"
    );
}

#[test]
fn walking_over_own_power_cog_does_not_permanently_destroy_it() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Team;
    use bota_testkit::TestServer;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [clock, _axe]) = TestServer::arena_duel_at(HeroId::RATTLETRAP, HeroId::AXE, 1200);
    s.hero(clock).level(8).skills(&[(AbilityId::POWER_COGS, 4)]);
    s.hero(clock).cast(AbilityId::POWER_COGS).until_cast();
    s.advance(ms(350));
    let cog_count = |s: &bota_testkit::TestServer| {
        s.view_of(clock)
            .units
            .iter()
            .filter(|u| {
                u.team == Team::Radiant && u.effects.iter().any(|e| e.id == EffectId::POWER_COG)
            })
            .count()
    };
    assert_eq!(cog_count(&s), 8);
    s.hero(clock).move_to(arena_east(500));
    s.advance(secs(1.5));
    assert_eq!(
        cog_count(&s),
        8,
        "walking over own Power Cogs must sink them, not destroy them"
    );
}

#[test]
fn hookshot_stun_radius_and_rocket_flare_vision_widen_with_aoe_bonuses() {
    use bota_proto::AbilityId;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::ItemSlot;
    use bota_proto::Order;
    use bota_proto::Target;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::arena_offset;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [clock, axe, sven]) = ScenarioBuilder::new()
        .no_creeps()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::RATTLETRAP)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::HOOKSHOT, 3)
                .learn(AbilityId::ROCKET_FLARE, 4),
            SeatSpec::dire(HeroId::AXE).at(arena_east(600)),
            SeatSpec::dire(HeroId::SVEN).at(arena_offset(600, 220)),
        ])
        .build();
    s.hero(clock).item("item_gungir");
    s.hero(axe)
        .root_self(secs(25.0))
        .disarm_self(secs(25.0))
        .at(arena_east(600));
    s.hero(sven)
        .root_self(secs(25.0))
        .disarm_self(secs(25.0))
        .at(arena_offset(600, 220));
    let m1 = s.checkpoint();
    s.hero(clock)
        .cast_on(AbilityId::HOOKSHOT, arena_east(600))
        .until_cast();
    s.advance(secs(2.3));
    assert!(s.ability_damage_since(clock, m1, AbilityId::HOOKSHOT, sven) > 0);

    // Drop Iron Branch at 630u east of ARENA_WEST (outside base 600u flare vision, inside 660u widened vision).
    let loot_spot = arena_east(630);
    s.hero(axe).item("item_branches").at(loot_spot);
    let slot = ItemSlot(
        s.view(axe)
            .items
            .iter()
            .position(|it| it.is_some())
            .expect("branch slot") as u8,
    );
    s.hero(axe).order(Order::Put {
        slot,
        target: Target::Pos(loot_spot),
    });
    s.advance(ms(200));
    s.hero(clock).at(arena_offset(-2500, 0));
    s.hero(axe).at(arena_east(3000));
    s.hero(sven).at(arena_offset(3000, 200));
    s.advance(ms(350));
    assert!(
        !s.view_of(clock)
            .loot
            .iter()
            .any(|l| l.pos.within(loot_spot, Fixed::from_int(32)))
    );

    s.hero(clock)
        .cast_on(AbilityId::ROCKET_FLARE, ARENA_WEST)
        .until_cast();
    s.wait_until(
        secs(4.0),
        "widened Rocket Flare reveals dropped branch at 630u",
        |s| {
            s.view_of(clock)
                .loot
                .iter()
                .any(|l| l.pos.within(loot_spot, Fixed::from_int(32)))
        },
    );
}
