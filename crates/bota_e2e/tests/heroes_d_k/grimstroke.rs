//! Behavioral protocol tests for Grimstroke (`npc_dota_hero_grimstroke`, Dota 7.42a).

use bota_proto::{
    AbilityId, AbilitySlot, EffectId, Fixed, HeroId, Inflictor, ItemId, Order, RejectReason,
    StatusFlags, TalentSlot, Team, Vec2,
};
use bota_testkit::{
    ARENA_WEST, ScenarioBuilder, SeatSpec, TestServer, arena_east, arena_offset, ms, secs,
};

#[test]
fn grimstroke_spawn_stats_742a_numbers_and_ink_trail_innate() {
    // 1. Spawn stats + Ink Trail L1 innate + attack applies Ink Trail + Break suppresses it.
    let (mut s, [grim, sd]) =
        TestServer::arena_duel_at(HeroId::GRIMSTROKE, HeroId::SHADOW_DEMON, 400);
    let st = s.view(grim);
    assert_eq!(st.attributes.strength, Fixed::from_int(21));
    assert_eq!(st.attributes.agility, Fixed::from_int(18));
    assert_eq!(st.attributes.intelligence, Fixed::from_int(25));
    assert_eq!(st.move_speed, Fixed::from_int(290));

    s.hero(sd)
        .level(6)
        .skills(&[(AbilityId::DEMONIC_PURGE, 1)])
        .scepter()
        .disarm_self(secs(30.0));
    s.hero(grim).attack(sd).until_hit();
    s.hero(grim).stop();
    s.advance(ms(100));
    assert!(s.view(sd).has_effect(EffectId::INK_TRAIL_DEBUFF));

    // Wait out Ink Trail debuff, then Break Grimstroke with Scepter Demonic Purge -> Ink Trail suppressed.
    s.wait_for_effect_end(sd, EffectId::INK_TRAIL_DEBUFF, secs(6.0));
    s.hero(sd)
        .cast_on(AbilityId::DEMONIC_PURGE, grim)
        .until_cast();
    s.wait_for_status(grim, StatusFlags::BROKEN, secs(2.0));
    s.hero(grim).attack(sd).until_hit();
    s.hero(grim).stop();
    s.advance(ms(100));
    assert!(
        !s.view(sd).has_effect(EffectId::INK_TRAIL_DEBUFF),
        "Break must suppress Ink Trail application"
    );

    // 2. 7.42a Stroke of Fate base damage [110, 160, 210, 260] on a 0% MR creep & Soulbind 800 cast range across ranks 1..=3.
    let (mut s2, [grim2, foe2]) = TestServer::arena_duel_at(HeroId::GRIMSTROKE, HeroId::PUDGE, 790);
    s2.hero(grim2)
        .level(18)
        .disarm_self(secs(30.0))
        .root_self(secs(30.0));
    s2.hero(foe2)
        .root_self(secs(30.0))
        .disarm_self(secs(30.0))
        .at(arena_east(790));
    // Learn rank 1 first (unlearned ability cannot toggle auto-cast), then toggle straight-line Stroke.
    s2.hero(grim2).skills(&[(AbilityId::STROKE_OF_FATE, 1)]);
    let q_slot = AbilitySlot(0);
    s2.hero(grim2).order(Order::ToggleAuto { slot: q_slot });
    s2.advance(ms(50));
    let mut got_dmg = Vec::new();
    for rank in 1..=4u8 {
        if rank > 1 {
            s2.hero(grim2).skills(&[(AbilityId::STROKE_OF_FATE, 1)]);
        }
        s2.hero(grim2).refresh();
        let creep = s2.spawn_demo_melee_creep(grim2, Team::Dire, arena_east(400));
        s2.unit(creep).root_self(secs(10.0)).disarm_self(secs(10.0));
        let mark = s2.checkpoint();
        s2.hero(grim2)
            .cast_on(AbilityId::STROKE_OF_FATE, arena_east(400))
            .until_cast();
        s2.wait_until(secs(2.0), "Stroke hits creep", |s| {
            s.events_for(grim2)
                .since(mark)
                .damaged_unit(creep.id())
                .by(Inflictor::Ability(AbilityId::STROKE_OF_FATE))
                .count()
                > 0
        });
        let dmg = s2
            .events_for(grim2)
            .since(mark)
            .damaged_unit(creep.id())
            .by(Inflictor::Ability(AbilityId::STROKE_OF_FATE))
            .amounts()[0];
        got_dmg.push(dmg);
        s2.hero(grim2).destroy(creep);
        let _ = rank;
    }
    assert_eq!(got_dmg, vec![110, 160, 210, 260]);

    // Soulbind casts from 790u without walking at all 3 ranks (800 cast range in 7.42a).
    let grim_pos = s2.view(grim2).pos;
    for _rank in 1..=3u8 {
        s2.hero(grim2)
            .skills(&[(AbilityId::SOULBIND, 1)])
            .refresh()
            .cast_on(AbilityId::SOULBIND, foe2)
            .until_cast();
        assert_eq!(s2.view(grim2).pos, grim_pos);
        assert!(
            !s2.view(grim2).ability_ready(AbilityId::SOULBIND),
            "Soulbind must cast from 790u without walking"
        );
    }
}

#[test]
fn stroke_of_fate_escalates_bends_leaves_path_vision_and_respects_bkb() {
    // 1. Straight-line (auto-cast ON) escalates damage per target hit, slows both, and hits BKB with dormant slow.
    let (mut s, [grim, foe1, foe2, bkb_foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::GRIMSTROKE)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::STROKE_OF_FATE, 4),
            SeatSpec::dire(HeroId::SVEN).at(arena_east(700)),
            SeatSpec::dire(HeroId::SVEN).at(arena_east(950)),
            SeatSpec::dire(HeroId::LION).at(arena_east(1400)),
        ])
        .build();
    for u in [grim, foe1, foe2, bkb_foe] {
        s.hero(u).root_self(secs(30.0)).disarm_self(secs(30.0));
    }
    s.hero(foe1).at(arena_east(700));
    s.hero(foe2).at(arena_east(950));
    s.hero(bkb_foe)
        .at(arena_east(1400))
        .item("item_black_king_bar");

    s.hero(grim).order(Order::ToggleAuto {
        slot: AbilitySlot(0),
    });
    s.advance(ms(50));
    let mark = s.checkpoint();
    s.hero(grim)
        .cast_on(AbilityId::STROKE_OF_FATE, arena_east(950))
        .until_cast();
    s.advance(secs(1.2));

    let dmg1 = s.ability_damage_since(grim, mark, AbilityId::STROKE_OF_FATE, foe1);
    let dmg2 = s.ability_damage_since(grim, mark, AbilityId::STROKE_OF_FATE, foe2);
    assert!(dmg1 > 0);
    assert!(
        dmg2 > dmg1,
        "second hero hit must take escalated damage: {dmg1} vs {dmg2}"
    );
    assert!(s.view(foe1).has_effect(EffectId::STROKE_OF_FATE_SLOW));
    assert!(s.view(foe2).has_effect(EffectId::STROKE_OF_FATE_SLOW));

    // BKB enemy takes mitigated Magical damage while slow stays dormant.
    s.hero(bkb_foe)
        .at(arena_east(750))
        .use_item("item_black_king_bar")
        .until_cast();
    let ms_bkb0 = s.view(bkb_foe).move_speed;
    let mark_bkb = s.checkpoint();
    s.hero(grim)
        .refresh()
        .cast_on(AbilityId::STROKE_OF_FATE, arena_east(750))
        .until_cast();
    s.advance(secs(1.2));
    assert!(
        s.ability_damage_since(grim, mark_bkb, AbilityId::STROKE_OF_FATE, bkb_foe) > 0,
        "7.42 BKB takes mitigated magical damage"
    );
    assert_eq!(
        s.view(bkb_foe).move_speed,
        ms_bkb0,
        "slow suppressed under BKB"
    );

    // 2. Default Stroke (auto-cast OFF) curves to hit an off-axis target at (650, 240) and leaves ~2s path vision in fog.
    let (mut s2, [grim2, off_axis]) = ScenarioBuilder::new()
        .no_creeps()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::GRIMSTROKE)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::STROKE_OF_FATE, 4),
            SeatSpec::dire(HeroId::LION).at(arena_offset(650, 240)),
        ])
        .build();
    s2.hero(grim2).root_self(secs(30.0)).disarm_self(secs(30.0));
    s2.hero(off_axis)
        .root_self(secs(30.0))
        .disarm_self(secs(30.0))
        .at(arena_offset(650, 240));
    let aim = arena_east(1300);

    // Auto-cast ON (straight) misses off-axis target.
    s2.hero(grim2).order(Order::ToggleAuto {
        slot: AbilitySlot(0),
    });
    s2.advance(ms(50));
    s2.hero(grim2)
        .cast_on(AbilityId::STROKE_OF_FATE, aim)
        .until_cast();
    s2.advance(secs(1.3));
    assert!(!s2.view(off_axis).has_effect(EffectId::STROKE_OF_FATE_SLOW));

    // Toggle back OFF (curved default) -> hits off-axis target AND grants lingering path vision even after Grimstroke teleports away.
    s2.hero(grim2).refresh().order(Order::ToggleAuto {
        slot: AbilitySlot(0),
    });
    s2.advance(ms(50));
    s2.hero(grim2)
        .cast_on(AbilityId::STROKE_OF_FATE, aim)
        .until_cast();
    s2.advance(secs(0.9));
    assert!(s2.view(off_axis).has_effect(EffectId::STROKE_OF_FATE_SLOW));
    // Move Grimstroke far west out of vision range -> lingering Stroke path vision keeps off_axis visible for >1.5s.
    s2.hero(grim2).at(arena_offset(-2200, 0));
    s2.advance(secs(0.6));
    assert!(
        s2.entity_of(grim2, off_axis).is_some(),
        "curved Stroke path vision must linger ~2s"
    );
}

#[test]
fn phantoms_embrace_silences_rends_refreshes_and_handles_bkb_or_target_death() {
    // 1. Unbroken 5s latch silences, deals DoT + rend burst (>300 total) and refreshes CD on return.
    let (mut s, [grim, foe]) = TestServer::arena_duel_at(HeroId::GRIMSTROKE, HeroId::PUDGE, 300);
    s.hero(grim)
        .level(7)
        .skills(&[(AbilityId::PHANTOMS_EMBRACE, 4)])
        .disarm_self(secs(30.0));
    s.hero(foe).disarm_self(secs(30.0));

    let hp0 = s.view(foe).hp;
    s.hero(grim)
        .cast_on(AbilityId::PHANTOMS_EMBRACE, foe)
        .until_cast();
    s.wait_for_effect(foe, EffectId::PHANTOMS_EMBRACE_DEBUFF, secs(2.0));
    assert!(s.view(foe).has_status(StatusFlags::SILENCED));

    let hp_mid = s.view(foe).hp;
    s.wait_for_effect_end(foe, EffectId::PHANTOMS_EMBRACE_DEBUFF, secs(6.0));
    s.advance(secs(1.0));
    assert!(s.view(foe).hp < hp_mid);
    assert!(s.view(foe).hp < hp0 - 300);
    assert!(
        s.view(grim).ability_ready(AbilityId::PHANTOMS_EMBRACE),
        "unbroken phantom must refresh Phantom's Embrace cooldown on return"
    );

    // 2. BKB drops latch without refreshing CD; target death refreshes CD only after phantom finishes returning.
    let (mut s2, [grim2, bkb_foe, dying_foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::GRIMSTROKE)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::PHANTOMS_EMBRACE, 4),
            SeatSpec::dire(HeroId::PUDGE).at(arena_east(500)),
            SeatSpec::dire(HeroId::LION).at(arena_east(500)),
        ])
        .build();
    for u in [grim2, bkb_foe, dying_foe] {
        s2.hero(u).root_self(secs(30.0)).disarm_self(secs(30.0));
    }
    s2.hero(bkb_foe)
        .at(arena_east(500))
        .item("item_black_king_bar");
    s2.hero(dying_foe).at(arena_east(500));

    s2.hero(grim2)
        .cast_on(AbilityId::PHANTOMS_EMBRACE, bkb_foe)
        .until_cast();
    s2.wait_for_effect(bkb_foe, EffectId::PHANTOMS_EMBRACE_DEBUFF, secs(2.0));
    s2.hero(bkb_foe)
        .use_item("item_black_king_bar")
        .until_cast();
    s2.advance(ms(100));
    assert!(
        !s2.view(bkb_foe)
            .has_effect(EffectId::PHANTOMS_EMBRACE_DEBUFF)
    );
    assert!(
        !s2.view(grim2).ability_ready(AbilityId::PHANTOMS_EMBRACE),
        "BKB drop must not refresh Phantom's Embrace cooldown"
    );

    s2.hero(grim2)
        .refresh()
        .cast_on(AbilityId::PHANTOMS_EMBRACE, dying_foe)
        .until_cast();
    s2.wait_for_effect(dying_foe, EffectId::PHANTOMS_EMBRACE_DEBUFF, secs(2.0));
    s2.hero(dying_foe).suicide();
    s2.wait_for_death(dying_foe, secs(1.0));
    // Immediately after death, phantom is still returning so CD is still > 0.
    assert!(
        !s2.view(grim2).ability_ready(AbilityId::PHANTOMS_EMBRACE),
        "CD must wait for phantom return flight"
    );
    s2.wait_until(secs(2.0), "returning phantom refreshes CD", |s| {
        s.view(grim2).ability_ready(AbilityId::PHANTOMS_EMBRACE)
    });
}

#[test]
fn ink_swell_friendly_only_tendrils_expiry_stun_and_shard_heal_dispel() {
    let (mut s, [grim, foe]) =
        TestServer::arena_duel_at(HeroId::GRIMSTROKE, HeroId::GRIMSTROKE, 200);
    s.hero(grim)
        .level(7)
        .skills(&[(AbilityId::INK_SWELL, 4)])
        .shard()
        .disarm_self(secs(25.0));
    s.hero(foe)
        .level(15)
        .skills(&[(AbilityId::STROKE_OF_FATE, 4)])
        .root_self(secs(25.0))
        .disarm_self(secs(25.0))
        .at(arena_east(200));

    // Cannot cast Ink Swell on an enemy.
    s.hero(grim)
        .try_cast_on(AbilityId::INK_SWELL, foe)
        .expect_rejected(RejectReason::WrongTargetKind);

    // Apply a real basic-dispellable slow via enemy Grimstroke's Stroke of Fate and damage Grimstroke.
    s.hero(foe)
        .cast_on(AbilityId::STROKE_OF_FATE, ARENA_WEST)
        .until_cast();
    s.wait_for_effect(grim, EffectId::STROKE_OF_FATE_SLOW, secs(2.0));
    s.hero(grim).set_pools(50, 100);
    let grim_hp0 = s.view(grim).hp;
    let foe_hp0 = s.view(foe).hp;

    s.hero(grim)
        .cast_on(AbilityId::INK_SWELL, grim)
        .until_cast();
    s.advance(ms(100));
    assert!(s.view(grim).has_effect(EffectId::INK_SWELL_BUFF));
    assert!(
        !s.view(grim).has_effect(EffectId::STROKE_OF_FATE_SLOW),
        "Shard Ink Swell must basic dispel on cast"
    );

    // Step through full 3s duration -> tendrils + explosion stun + Shard heal.
    s.wait_for_effect_end(grim, EffectId::INK_SWELL_BUFF, secs(4.0));
    s.advance(ms(100));
    assert!(s.view(foe).hp < foe_hp0 - 200);
    assert!(s.view(foe).has_effect(EffectId::STUNNED));
    assert!(s.view(grim).hp > grim_hp0, "Shard must heal buffed ally");
}

#[test]
fn dark_portrait_scepter_spawns_debuff_immune_illusion_cap_ms_and_lotus_reflection() {
    // 1. Scepter Dark Portrait spawns debuff-immune allied illusion with +25% MS, Ink Trail, 125% dealt / 275% taken, cap <= 2.
    let (mut s, [grim, foe]) = TestServer::arena_duel_at(HeroId::GRIMSTROKE, HeroId::PUDGE, 400);
    s.hero(grim)
        .level(12)
        .skills(&[(AbilityId::SOULBIND, 2)])
        .scepter()
        .disarm_self(secs(30.0));
    s.hero(foe).disarm_self(secs(30.0));
    let foe_base_ms = s.view(foe).move_speed;

    s.hero(grim)
        .cast_on(AbilityId::DARK_PORTRAIT, foe)
        .until_cast();
    s.wait_until(secs(1.0), "Dark Portrait illusion spawns", |s| {
        !s.illusions_on_team(grim, Team::Radiant).is_empty()
    });
    let illu = s.illusions_on_team(grim, Team::Radiant)[0];
    let iv = s.unit_view(illu);
    assert_eq!(iv.team, Team::Radiant);
    assert!(iv.has_effect(EffectId::DARK_PORTRAIT_BUFF));
    assert!(iv.has_status(StatusFlags::DEBUFF_IMMUNE));
    assert!(
        iv.move_speed >= foe_base_ms.mul_ratio(125, 100) - Fixed::ONE,
        "Dark Portrait illusion gets +25% move speed (base={foe_base_ms}, illu={})",
        iv.move_speed
    );
    // Dark Portrait illusion carries Ink Trail innate: attacking foe applies INK_TRAIL_DEBUFF.
    s.unit(illu).attack(foe).until_hit();
    s.unit(illu).stop();
    s.advance(ms(100));
    assert!(
        s.view(foe).has_effect(EffectId::INK_TRAIL_DEBUFF),
        "Dark Portrait illusion must inherit Ink Trail"
    );

    // Casting 2 more times respects MAX_PORTRAITS_PER_OWNER = 2.
    for _ in 0..2 {
        s.hero(grim)
            .refresh()
            .cast_on(AbilityId::DARK_PORTRAIT, foe)
            .until_cast();
        s.advance(ms(150));
    }
    assert!(s.illusions_on_team(grim, Team::Radiant).len() <= 2);

    // 2. Lotus Orb reflects Dark Portrait even though enemy does not carry Scepter.
    let (mut s2, [grim2, foe2]) = TestServer::arena_duel_at(HeroId::GRIMSTROKE, HeroId::PUDGE, 300);
    s2.hero(grim2).scepter().disarm_self(secs(20.0));
    s2.hero(foe2)
        .item(ItemId::LOTUS_ORB)
        .disarm_self(secs(20.0));
    s2.hero(foe2)
        .use_item_on(ItemId::LOTUS_ORB, foe2)
        .until_cast();
    s2.hero(grim2)
        .cast_on(AbilityId::DARK_PORTRAIT, foe2)
        .until_cast();
    s2.advance(ms(300));
    assert_eq!(s2.illusions_on_team(grim2, Team::Radiant).len(), 1);
    assert_eq!(
        s2.illusions_on_team(foe2, Team::Dire).len(),
        1,
        "Lotus-reflected Dark Portrait must spawn an enemy-owned portrait using the original Scepter"
    );
}

#[test]
fn soulbind_pierces_bkb_duplicates_spells_and_items_respects_shields_and_talent() {
    // 1. Soulbind pierces BKB, leashes both, duplicates Phantom without infinite loop, and Linken's blocks Soulbind.
    let (mut s, [grim, primary, secondary, linkens_foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::GRIMSTROKE)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::PHANTOMS_EMBRACE, 4)
                .learn(AbilityId::SOULBIND, 3)
                .talent(TalentSlot(3)), // L15R +25% Soulbind reflected spell damage
            SeatSpec::dire(HeroId::PUDGE).at(arena_east(350)),
            SeatSpec::dire(HeroId::LION).at(arena_east(500)),
            SeatSpec::dire(HeroId::SVEN).at(arena_offset(350, 200)),
        ])
        .build();
    for u in [grim, primary, secondary, linkens_foe] {
        s.hero(u).root_self(secs(30.0)).disarm_self(secs(30.0));
    }
    s.hero(primary)
        .at(arena_east(350))
        .item("item_black_king_bar");
    s.hero(secondary).at(arena_east(500));
    s.hero(linkens_foe)
        .at(arena_offset(350, 200))
        .item(ItemId::LINKENS_SPHERE);

    s.hero(primary).use_item("item_black_king_bar").until_cast();
    s.hero(grim)
        .cast_on(AbilityId::SOULBIND, primary)
        .until_cast();
    s.advance(ms(200));
    assert!(s.view(primary).has_effect(EffectId::SOULBIND));
    assert!(s.view(secondary).has_effect(EffectId::SOULBIND));
    assert!(s.view(primary).has_status(StatusFlags::LEASHED));
    assert!(s.view(secondary).has_status(StatusFlags::LEASHED));

    // Phantom's Embrace on secondary lands on secondary and falls off debuff-immune primary without loop.
    s.hero(grim)
        .cast_on(AbilityId::PHANTOMS_EMBRACE, secondary)
        .until_cast();
    s.wait_for_effect(secondary, EffectId::PHANTOMS_EMBRACE_DEBUFF, secs(2.0));
    assert!(
        !s.view(primary)
            .has_effect(EffectId::PHANTOMS_EMBRACE_DEBUFF)
    );

    // Linken's Sphere blocks Soulbind on linkens_foe.
    s.hero(grim)
        .refresh()
        .cast_on(AbilityId::SOULBIND, linkens_foe)
        .until_cast();
    s.advance(ms(200));
    assert!(!s.view(linkens_foe).has_effect(EffectId::SOULBIND));

    // 2. Soulbind item copy (Dagon): Linken's on secondary blocks copy; Lotus Orb reflects copy + L15R adds exact +25% damage (400 vs 500 raw).
    let (mut s2, [grim2, foe_a, foe_b]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::GRIMSTROKE)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::SOULBIND, 3)
                .talent(TalentSlot(3)),
            SeatSpec::dire(HeroId::PUDGE).at(arena_east(300)),
            SeatSpec::dire(HeroId::PUDGE).at(arena_east(450)),
        ])
        .build();
    for u in [grim2, foe_a, foe_b] {
        s2.hero(u).root_self(secs(30.0)).disarm_self(secs(30.0));
    }
    s2.hero(grim2).item(ItemId::DAGON);
    s2.hero(foe_a).at(arena_east(300));
    s2.hero(foe_b)
        .at(arena_east(450))
        .item(ItemId::LINKENS_SPHERE)
        .item(ItemId::LOTUS_ORB);

    s2.hero(grim2)
        .cast_on(AbilityId::SOULBIND, foe_a)
        .until_cast();
    s2.advance(ms(200));
    let mark1 = s2.checkpoint();
    s2.hero(grim2)
        .use_item_on(ItemId::DAGON, foe_a)
        .until_cast();
    s2.advance(ms(100));
    assert_eq!(
        s2.events_for(grim2)
            .since(mark1)
            .damaged(foe_b)
            .by(Inflictor::Item(ItemId::DAGON))
            .total(),
        0,
        "secondary Linken's Sphere must block Soulbind Dagon copy"
    );
    assert!(
        s2.view(foe_b).item(ItemId::LINKENS_SPHERE).cooldown_left > 0,
        "secondary Linken's Sphere must go on cooldown"
    );

    // Drop Linken's Sphere (since Cheat::Refresh refreshes all heroes' items) and activate Lotus Orb on secondary ->
    // original takes 400 raw (292), copy takes 500 raw (365), Lotus reflects onto Grimstroke.
    s2.hero(foe_b)
        .drop_item(ItemId::LINKENS_SPHERE, arena_east(500));
    s2.hero(foe_b)
        .use_item_on(ItemId::LOTUS_ORB, foe_b)
        .until_cast();
    let mark2 = s2.checkpoint();
    s2.hero(grim2)
        .refresh()
        .use_item_on(ItemId::DAGON, foe_a)
        .until_cast();
    s2.advance(ms(150));
    let dmg_a = s2
        .events_for(grim2)
        .since(mark2)
        .damaged(foe_a)
        .by(Inflictor::Item(ItemId::DAGON))
        .total();
    let dmg_b = s2
        .events_for(grim2)
        .since(mark2)
        .damaged(foe_b)
        .by(Inflictor::Item(ItemId::DAGON))
        .total();
    let reflected = s2
        .events_for(grim2)
        .since(mark2)
        .damaged(grim2)
        .by(Inflictor::Item(ItemId::DAGON))
        .total();
    assert_eq!(dmg_a, 292, "primary Pudge (27% MR) takes 400 -> 292");
    assert_eq!(dmg_b, 365, "L15R +25% Soulbind copy deals 500 -> 365");
    assert!(
        reflected > 0,
        "Lotus Orb must reflect copied Dagon back onto Grimstroke"
    );
}

#[test]
fn soulbind_waits_for_second_target_clamps_rebinds_and_ignores_illusions() {
    // 1. Single target is NOT leashed until second enemy enters latch radius; walking apart clamps; killing second unleashes and rebinds to third.
    let (mut s, [grim, first, second, third]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::GRIMSTROKE)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::SOULBIND, 3),
            SeatSpec::dire(HeroId::PUDGE).at(arena_east(300)),
            SeatSpec::dire(HeroId::LION).at(arena_east(1500)),
            SeatSpec::dire(HeroId::LION).at(arena_east(1800)),
        ])
        .build();
    for u in [grim, first, second, third] {
        s.hero(u).disarm_self(secs(30.0));
    }
    s.hero(grim).root_self(secs(30.0));

    s.hero(grim)
        .cast_on(AbilityId::SOULBIND, first)
        .until_cast();
    s.advance(ms(150));
    assert!(!s.view(first).has_status(StatusFlags::LEASHED));

    // Bring second within 550u -> both become leashed.
    s.hero(second).at(arena_east(820));
    s.advance(ms(150));
    assert!(s.view(first).has_status(StatusFlags::LEASHED));
    assert!(s.view(second).has_status(StatusFlags::LEASHED));

    // Pull second beyond latch radius -> Soulbind clamps both inward.
    let first_before = s.view(first).pos;
    let far_pos = first_before + Vec2::from_ints(660, 0);
    s.hero(second).at(far_pos);
    s.advance(ms(100));
    assert!(s.view(first).pos.x > first_before.x);
    assert!(s.view(second).pos.x < far_pos.x);

    // Kill second -> first unleashes; move third within 550u -> first and third rebind.
    s.hero(second).suicide();
    s.wait_for_death(second, secs(1.0));
    s.advance(ms(100));
    assert!(!s.view(first).has_status(StatusFlags::LEASHED));
    let rebind_pos = s.view(first).pos + Vec2::from_ints(250, 0);
    s.hero(third).at(rebind_pos);
    s.advance(ms(150));
    assert!(s.view(first).has_status(StatusFlags::LEASHED));
    assert!(s.view(third).has_status(StatusFlags::LEASHED));

    // 2. Soulbind ignores nearby Manta illusions and binds real partner instead.
    let (mut s2, [grim2, primary2, partner2]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::GRIMSTROKE)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::SOULBIND, 3),
            SeatSpec::dire(HeroId::PUDGE).at(arena_east(300)),
            SeatSpec::dire(HeroId::SVEN).at(arena_east(600)),
        ])
        .build();
    for u in [grim2, primary2, partner2] {
        s2.hero(u).disarm_self(secs(25.0));
    }
    s2.hero(primary2)
        .item(ItemId::MANTA)
        .use_item(ItemId::MANTA)
        .until_cast();
    s2.wait_until(secs(1.0), "Manta illusions spawn", |s| {
        !s.illusions_on_team(primary2, Team::Dire).is_empty()
    });
    let illu = s2.illusions_on_team(primary2, Team::Dire)[0];
    let close = s2.view(primary2).pos + Vec2::from_ints(50, 0);
    s2.unit(illu)
        .root_self(secs(15.0))
        .at(close)
        .disarm_self(secs(15.0));
    s2.hero(partner2).root_self(secs(15.0)).at(arena_east(600));

    // Manta disguises primary2's wire ID in Radiant's view; resolve primary2 by position in grim2's view.
    let primary2_pos = s2.view(primary2).pos;
    let primary2_wire = s2
        .view_of(grim2)
        .units
        .iter()
        .find(|u| u.team == Team::Dire && u.pos.within(primary2_pos, Fixed::from_int(8)))
        .expect("grim2 sees primary2 at its position")
        .id;
    let soulbind_slot = bota_proto::AbilitySlot(
        s2.view(grim2)
            .abilities
            .iter()
            .position(|a| a.id == AbilityId::SOULBIND)
            .unwrap() as u8,
    );
    s2.hero(grim2).order(Order::Cast {
        slot: soulbind_slot,
        target: bota_proto::Target::Unit(primary2_wire),
    });
    s2.advance(secs(0.6));
    assert!(s2.view(partner2).has_effect(EffectId::SOULBIND));
    assert!(!s2.unit_view(illu).has_effect(EffectId::SOULBIND));
}

#[test]
fn soulbind_duplicates_fiends_grip_and_flaming_lasso_onto_both_victims() {
    // 1. Ally Bane's Fiend's Grip grips and damages both Soulbound victims for a single channel.
    let (mut s, [grim, bane, foe1, foe2]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::GRIMSTROKE)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::SOULBIND, 3),
            SeatSpec::radiant(HeroId::BANE)
                .at(arena_east(100))
                .level(6)
                .learn(AbilityId::FIENDS_GRIP, 1),
            SeatSpec::dire(HeroId::PUDGE).at(arena_east(300)),
            SeatSpec::dire(HeroId::SVEN).at(arena_east(460)),
        ])
        .build();
    for u in [grim, bane, foe1, foe2] {
        s.hero(u).disarm_self(secs(25.0));
    }
    s.hero(grim).cast_on(AbilityId::SOULBIND, foe1).until_cast();
    s.advance(ms(150));
    let hp1 = s.view(foe1).hp;
    let hp2 = s.view(foe2).hp;
    s.hero(bane)
        .cast_on(AbilityId::FIENDS_GRIP, foe1)
        .until_cast();
    s.advance(secs(1.2));
    assert!(s.view(bane).channel.is_some());
    assert!(s.view(foe1).has_effect(EffectId::BANE_FIENDS_GRIP));
    assert!(s.view(foe2).has_effect(EffectId::BANE_FIENDS_GRIP));
    assert!(s.view(foe1).hp < hp1);
    assert!(s.view(foe2).hp < hp2);

    // 2. Ally Batrider's Flaming Lasso lassoes and drags both Soulbound victims.
    let (mut s2, [grim2, bat, v1, v2]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::GRIMSTROKE)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::SOULBIND, 3),
            SeatSpec::radiant(HeroId::BATRIDER)
                .at(arena_east(150))
                .level(6)
                .learn(AbilityId::FLAMING_LASSO, 1),
            SeatSpec::dire(HeroId::PUDGE).at(arena_east(300)),
            SeatSpec::dire(HeroId::SVEN).at(arena_east(460)),
        ])
        .build();
    for u in [grim2, bat, v1, v2] {
        s2.hero(u).disarm_self(secs(25.0));
    }
    s2.hero(grim2).cast_on(AbilityId::SOULBIND, v1).until_cast();
    s2.advance(ms(150));
    let pos1 = s2.view(v1).pos;
    let pos2 = s2.view(v2).pos;
    s2.hero(bat)
        .cast_on(AbilityId::FLAMING_LASSO, v1)
        .until_cast();
    s2.hero(bat).move_to(arena_offset(-200, 0));
    s2.advance(secs(0.6));
    assert!(s2.view(v1).has_effect(EffectId::FLAMING_LASSO));
    assert!(s2.view(v2).has_effect(EffectId::FLAMING_LASSO));
    assert_ne!(s2.view(v1).pos, pos1);
    assert_ne!(s2.view(v2).pos, pos2);
}

#[test]
fn ink_trail_tracks_invisible_hero_for_source_team_and_phantom_grants_200_vision() {
    // 1. Ink Trail reveals an invisible enemy 2300u away to Grimstroke's team.
    let (mut s, [grim, nyx]) = ScenarioBuilder::new()
        .no_creeps()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::GRIMSTROKE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::NYX_ASSASSIN)
                .at(arena_east(300))
                .level(6)
                .learn(AbilityId::VENDETTA, 1),
        ])
        .build();
    s.hero(nyx).disarm_self(secs(20.0));
    s.hero(grim).attack(nyx).until_hit();
    s.hero(grim).stop();
    s.wait_for_effect(nyx, EffectId::INK_TRAIL_DEBUFF, secs(1.0));
    s.hero(nyx).cast(AbilityId::VENDETTA).until_cast();
    s.hero(nyx).at(arena_east(2300));
    s.advance(ms(150));
    assert!(s.view(nyx).has_status(StatusFlags::INVISIBLE));
    assert!(
        s.entity_of(grim, nyx).is_some(),
        "Ink Trail must keep an invisible far enemy visible to Grimstroke's team"
    );
    // Once Ink Trail expires, Radiant loses sight of invisible Nyx.
    s.wait_for_effect_end(nyx, EffectId::INK_TRAIL_DEBUFF, secs(6.0));
    s.advance(ms(100));
    assert!(s.entity_of(grim, nyx).is_none());

    // 2. Phantom unit grants 200u vision radius around latched target (reveals enemy at 150u, not at 300u).
    let (mut s2, [grim2, target, near_foe, far_foe]) = ScenarioBuilder::new()
        .no_creeps()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::GRIMSTROKE)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::PHANTOMS_EMBRACE, 4),
            SeatSpec::dire(HeroId::PUDGE).at(arena_east(300)),
            SeatSpec::dire(HeroId::LION).at(arena_east(450)),
            SeatSpec::dire(HeroId::SVEN).at(arena_east(600)),
        ])
        .build();
    for u in [grim2, target, near_foe, far_foe] {
        s2.hero(u).root_self(secs(20.0)).disarm_self(secs(20.0));
    }
    s2.hero(grim2)
        .cast_on(AbilityId::PHANTOMS_EMBRACE, target)
        .until_cast();
    s2.wait_for_effect(target, EffectId::PHANTOMS_EMBRACE_DEBUFF, secs(2.0));
    // Move Grimstroke far away so only Phantom's 200u vision remains around target.
    s2.hero(grim2).at(arena_offset(-2200, 0));
    s2.advance(ms(150));
    assert!(s2.entity_of(grim2, near_foe).is_some());
    assert!(s2.entity_of(grim2, far_foe).is_none());
}

#[test]
fn grimstroke_dark_portrait_uses_half_potency_for_the_cloned_diffusal_blade() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Team;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [grim, axe, sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::GRIMSTROKE)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .item("item_ultimate_scepter")
                .refresh(),
            SeatSpec::dire(HeroId::AXE)
                .at(ARENA_WEST + Vec2::from_ints(250, 0))
                .item("item_diffusal_blade"),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(325, 0)),
        ])
        .build();
    s.hero(sven).refresh();
    s.hero(grim)
        .cast_on(AbilityId::DARK_PORTRAIT, axe)
        .until_cast_within(secs(1.0));
    s.wait_until(secs(1.5), "Dark Portrait illusion", |srv| {
        srv.find_unit(grim, |u| {
            u.team == Team::Radiant && u.hero == Some(HeroId::AXE)
        })
        .is_some()
    });
    let illu = s.require_unit(grim, |u| {
        u.team == Team::Radiant && u.hero == Some(HeroId::AXE)
    });
    let before = s.view(sven).mana;
    let hp0 = s.view(sven).hp;
    s.unit(illu).attack(sven);
    s.wait_until(secs(2.0), "Portrait hits Sven", |srv| {
        srv.view(sven).hp < hp0
    });
    assert_eq!(before - s.view(sven).mana, 20);
}

#[test]
fn grimstroke_soulbind_applies_ink_trail_to_the_bound_enemy() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    // Owner DOTA_BUG ruling S11-06: Soulbind applies Ink Trail to the bound target.
    let (mut s, [grim, axe, sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::GRIMSTROKE)
                .at(ARENA_WEST)
                .learn(AbilityId::SOULBIND, 1),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(245, 0)),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(400, 0)),
        ])
        .build();
    s.disarm_all(&[grim, axe, sven], secs(10.0));
    s.hero(grim)
        .cast_on(AbilityId::SOULBIND, axe)
        .until_effect(axe, EffectId::SOULBIND);
    assert!(s.view(axe).has_effect(EffectId::INK_TRAIL_DEBUFF));
}

#[test]
fn grimstroke_stroke_of_fate_counts_illusions_as_heroes() {
    use bota_proto::AbilityId;
    use bota_proto::EventKind;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::ItemId;
    use bota_proto::Team;
    use bota_testkit::TestServer;
    use bota_testkit::arena_east;
    use bota_testkit::arena_offset;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let cast_stroke = |with_illu: bool| -> i32 {
        let (mut s, [grim, sven]) =
            TestServer::arena_duel_at(HeroId::GRIMSTROKE, HeroId::SVEN, 700);
        s.hero(grim)
            .level(7)
            .skills(&[(AbilityId::STROKE_OF_FATE, 4)])
            .toggle_auto(AbilityId::STROKE_OF_FATE);
        s.hero(sven)
            .root_self(secs(10.0))
            .disarm_self(secs(10.0))
            .at(arena_east(700));
        if with_illu {
            s.hero(sven)
                .item(ItemId::MANTA)
                .use_item(ItemId::MANTA)
                .until_cast();
            s.advance(ms(300));
            let illus = s.illusions_on_team(sven, Team::Dire);
            assert_eq!(illus.len(), 2);
            s.hero(sven).at(arena_east(700)).root_self(secs(10.0));
            s.unit(illus[0])
                .at(arena_east(350))
                .root_self(secs(10.0))
                .disarm_self(secs(10.0));
            s.unit(illus[1])
                .at(arena_offset(700, 800))
                .root_self(secs(10.0))
                .disarm_self(secs(10.0));
        }
        let mark = s.checkpoint();
        s.hero(grim)
            .cast_on(AbilityId::STROKE_OF_FATE, arena_east(900))
            .until_cast();
        s.advance(secs(2.3));
        let hits: Vec<(bota_proto::EntityId, i32)> = s
            .events_for(sven)
            .since(mark)
            .all()
            .filter_map(|e| match e.kind {
                EventKind::Damaged {
                    target,
                    amount,
                    inflictor: Some(Inflictor::Ability(AbilityId::STROKE_OF_FATE)),
                    ..
                } => Some((target, amount)),
                _ => None,
            })
            .collect();
        if with_illu {
            assert_eq!(hits.len(), 2);
        }
        let sven_id = s.entity_of(sven, sven).unwrap();
        hits.into_iter()
            .find_map(|(t, a)| (t == sven_id).then_some(a))
            .expect("real Sven hit")
    };
    let delta = cast_stroke(true) - cast_stroke(false);
    assert!(
        (24..=32).contains(&delta),
        "illusion adds creep bonus (+40 raw ~26-30 post-MR), got delta={delta}"
    );
}

#[test]
fn grimstroke_soulbind_fails_to_duplicate_reflected_spells() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_proto::StatusFlags;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::arena_offset;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [grim, sven, lion, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::GRIMSTROKE)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::SOULBIND, 1),
            SeatSpec::radiant(HeroId::SVEN).at(arena_east(200)),
            SeatSpec::dire(HeroId::LION)
                .at(arena_east(500))
                .learn(AbilityId::HEX, 1),
            SeatSpec::dire(HeroId::AXE).at(arena_offset(500, 250)),
        ])
        .build();
    s.hero(sven)
        .item(ItemId::LOTUS_ORB)
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    s.hero(lion).root_self(secs(10.0)).disarm_self(secs(10.0));
    s.hero(axe).root_self(secs(10.0)).disarm_self(secs(10.0));

    s.hero(grim).cast_on(AbilityId::SOULBIND, lion).until_cast();
    s.wait_for_effect(lion, EffectId::SOULBIND, secs(0.8));
    assert!(s.view(axe).has_effect(EffectId::SOULBIND));
    s.hero(sven)
        .use_item_on(ItemId::LOTUS_ORB, sven)
        .until_cast();
    s.hero(lion).cast_on(AbilityId::HEX, sven).until_cast();
    s.advance(ms(350));
    assert!(s.view(lion).has_status(StatusFlags::HEXED));
    assert!(s.view(axe).has_status(StatusFlags::HEXED));
}

#[test]
fn grimstroke_soulbind_ignores_primary_status_resistance() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::arena_offset;
    use bota_testkit::secs;

    let (mut s, [grim, sven, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::GRIMSTROKE)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::SOULBIND, 1),
            SeatSpec::dire(HeroId::SVEN).at(arena_east(400)),
            SeatSpec::dire(HeroId::AXE).at(arena_offset(400, 250)),
        ])
        .build();
    s.hero(sven)
        .item("item_sange_and_yasha")
        .root_self(secs(15.0))
        .disarm_self(secs(15.0));
    s.hero(axe).root_self(secs(15.0)).disarm_self(secs(15.0));
    assert!(s.view(sven).status_resist > Fixed::ZERO);

    s.hero(grim).cast_on(AbilityId::SOULBIND, sven).until_cast();
    s.wait_for_effect(sven, EffectId::SOULBIND, secs(0.8));
    assert!(s.view(axe).has_effect(EffectId::SOULBIND));
    s.advance(secs(4.7));
    assert!(
        s.view(sven).has_effect(EffectId::SOULBIND) && s.view(axe).has_effect(EffectId::SOULBIND)
    );
    s.advance(secs(0.6));
    assert!(
        !s.view(sven).has_effect(EffectId::SOULBIND) && !s.view(axe).has_effect(EffectId::SOULBIND)
    );
}

#[test]
fn grimstroke_dark_portrait_suffers_illusion_vision_penalty() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Team;
    use bota_testkit::TestServer;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [grim, sven]) = TestServer::arena_duel_at(HeroId::GRIMSTROKE, HeroId::SVEN, 500);
    s.time_of_day(false);
    s.hero(grim).scepter();
    s.hero(sven)
        .root_self(secs(10.0))
        .disarm_self(secs(10.0))
        .at(arena_east(500));
    let sven_vis = s.view(sven).vision_radius.unwrap().to_int();
    assert_eq!(sven_vis, 1800);
    s.hero(grim)
        .cast_on(AbilityId::DARK_PORTRAIT, sven)
        .until_cast();
    s.advance(ms(500));
    let portrait_vis = s
        .view_of(grim)
        .units
        .iter()
        .find(|u| u.team == Team::Radiant && u.is_illusion && u.hero == Some(HeroId::SVEN))
        .expect("Dark Portrait Sven illusion")
        .vision_radius
        .unwrap()
        .to_int();
    assert_eq!(portrait_vis, sven_vis);
}

#[test]
fn grimstroke_illusion_ink_trail_grants_zero_damage_reduction_to_grimstroke() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_proto::Order;
    use bota_proto::Target;
    use bota_proto::Team;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::TestServer;
    use bota_testkit::arena_east;
    use bota_testkit::arena_offset;
    use bota_testkit::ms;
    use bota_testkit::secs;

    for use_portrait in [false, true] {
        let (mut s, [grim, sven]) =
            TestServer::arena_duel_at(HeroId::GRIMSTROKE, HeroId::SVEN, 150);
        s.hero(grim).level(20).disarm_self(secs(30.0));
        if use_portrait {
            s.hero(grim).scepter();
        } else {
            s.hero(grim).item(ItemId::MANTA);
        }
        s.hero(sven)
            .item(ItemId::RAPIER)
            .root_self(secs(30.0))
            .at(arena_east(150));
        let m0 = s.checkpoint();
        s.hero(sven).attack(grim).until_hit();
        s.hero(sven).stop();
        let baseline = s
            .events_for(grim)
            .since(m0)
            .damaged(grim)
            .by_attack()
            .amounts()[0];
        assert!(!s.view(sven).has_effect(EffectId::INK_TRAIL_DEBUFF));

        s.hero(grim).refresh();
        if use_portrait {
            s.hero(grim)
                .at(arena_offset(-400, 0))
                .cast_on(AbilityId::DARK_PORTRAIT, sven)
                .until_cast();
        } else {
            s.hero(grim).use_item(ItemId::MANTA).until_cast();
            s.advance(ms(300));
            let ill = s.illusions_on_team(grim, Team::Radiant)[0];
            s.hero(grim).at(arena_offset(-700, 0));
            s.unit(ill).attack(sven);
        }
        s.wait_for_effect(sven, EffectId::INK_TRAIL_DEBUFF, secs(2.5));
        s.hero(grim).at(ARENA_WEST);
        let grim_pos = s.view(grim).pos;
        let grim_for_sven = s
            .view_of(sven)
            .units
            .iter()
            .filter(|u| u.team == Team::Radiant && u.hero == Some(HeroId::GRIMSTROKE))
            .min_by_key(|u| (u.pos - grim_pos).length_squared())
            .expect("Grimstroke visible to Sven")
            .id;
        let m1 = s.checkpoint();
        s.hero(sven).order(Order::Attack {
            target: Target::Unit(grim_for_sven),
        });
        s.wait_until(secs(2.0), "Sven hits Grimstroke", |s| {
            s.events_for(grim)
                .since(m1)
                .damaged(grim)
                .by_attack()
                .count()
                >= 1
        });
        s.hero(sven).stop();
        let reduced = s
            .events_for(grim)
            .since(m1)
            .damaged(grim)
            .by_attack()
            .amounts()[0];
        assert!(s.view(sven).has_effect(EffectId::INK_TRAIL_DEBUFF));
        let expected = baseline * 85 / 100;
        assert!(
            (reduced - expected).abs() <= 6,
            "portrait={use_portrait}, base={baseline}, red={reduced}"
        );
    }
}

#[test]
fn grimstroke_soulbind_fails_to_duplicate_items_past_cast_range() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [grim, sven, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::GRIMSTROKE)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::SOULBIND, 1),
            SeatSpec::dire(HeroId::SVEN).at(arena_east(500)),
            SeatSpec::dire(HeroId::AXE).at(arena_east(950)),
        ])
        .build();
    s.hero(grim).item(ItemId::CYCLONE);
    s.hero(sven).root_self(secs(10.0)).disarm_self(secs(10.0));
    s.hero(axe).root_self(secs(10.0)).disarm_self(secs(10.0));
    s.hero(grim).cast_on(AbilityId::SOULBIND, sven).until_cast();
    s.wait_for_effect(sven, EffectId::SOULBIND, secs(0.8));
    assert!(s.view(axe).has_effect(EffectId::SOULBIND));
    s.hero(grim).use_item_on(ItemId::CYCLONE, sven).until_cast();
    s.advance(ms(300));
    assert!(s.view(sven).has_effect(EffectId::CYCLONE));
    assert!(s.view(axe).has_effect(EffectId::CYCLONE));
}
