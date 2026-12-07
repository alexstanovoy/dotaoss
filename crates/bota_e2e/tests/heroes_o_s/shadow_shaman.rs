//! Shadow Shaman (`npc_dota_hero_shadow_shaman`) Dota 7.42 behavioral E2E tests.

use bota_core::NeutralKind;
use bota_proto::{
    AbilityId as Ab, ControlKind, DraftedKit, EffectId as Ef, HeroId, Inflictor, SlotId,
    StatusFlags, Team, UnitKind, Vec2,
};
use bota_testkit::{ScenarioBuilder, SeatSpec, ms, secs};

const HOME: Vec2 = Vec2::from_ints(8000, 5200);

#[test]
fn ether_shock_cone_multi_target_bkb_linkens_and_l25_talent() {
    let (mut s, [ss, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_SHAMAN)
                .at(HOME)
                .level(25)
                .learn(Ab::ETHER_SHOCK, 4),
            SeatSpec::dire(HeroId::PUDGE)
                .at(HOME + Vec2::from_ints(400, 0))
                .level(1)
                .item("item_black_king_bar"),
        ])
        .build();
    s.hero(ss).control(ss, ControlKind::Disarm, secs(20.0));
    s.hero(foe).control(foe, ControlKind::Disarm, secs(20.0));
    let c_front = s.spawn_demo_neutral_at(
        ss,
        NeutralKind::CentaurKhan,
        HOME + Vec2::from_ints(450, 60),
    );
    let c_back = s.spawn_demo_neutral_at(
        ss,
        NeutralKind::CentaurKhan,
        HOME + Vec2::from_ints(-300, 0),
    );
    s.hero(ss)
        .stun(c_front, secs(20.0))
        .stun(c_back, secs(20.0));

    let m0 = s.checkpoint();
    s.hero(ss).cast_on(Ab::ETHER_SHOCK, foe).until_cast();
    s.advance(ms(150));
    let foe_dmg = s
        .events_for(foe)
        .since(m0)
        .damaged(foe)
        .by(Inflictor::Ability(Ab::ETHER_SHOCK))
        .amounts();
    let front_dmg = s
        .events_for(ss)
        .since(m0)
        .damaged_unit(c_front.id())
        .by(Inflictor::Ability(Ab::ETHER_SHOCK))
        .total();
    let back_dmg = s
        .events_for(ss)
        .since(m0)
        .damaged_unit(c_back.id())
        .by(Inflictor::Ability(Ab::ETHER_SHOCK))
        .total();
    assert_eq!(foe_dmg, [234], "L4 Ether Shock 320 through 27% MR = 234");
    assert_eq!(
        front_dmg, 320,
        "Ether Shock hits secondary enemy in cone for 320"
    );
    assert_eq!(back_dmg, 0, "Ether Shock does not hit enemy behind caster");

    // 7.42 BKB: casting on creep hits BKB'd secondary hero in cone with +60% MR (94 dmg).
    s.hero(ss).refresh_hero(true, true);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let m_bkb = s.checkpoint();
    s.hero(ss).cast_on(Ab::ETHER_SHOCK, c_front).until_cast();
    s.advance(ms(150));
    let bkb_dmg = s
        .events_for(foe)
        .since(m_bkb)
        .damaged(foe)
        .by(Inflictor::Ability(Ab::ETHER_SHOCK))
        .amounts();
    assert_eq!(
        bkb_dmg,
        [94],
        "BKB secondary hero takes 94 mitigated magical damage"
    );

    // L25R +250 Ether Shock damage hits for 417 through 27% MR (before adding +INT Linken's Sphere).
    s.advance(secs(9.2));
    s.hero(foe).set_pools(100, 100);
    s.hero(ss)
        .talent("special_bonus_unique_shadow_shaman_3")
        .refresh_hero(true, true);
    let m_l25 = s.checkpoint();
    s.hero(ss).cast_on(Ab::ETHER_SHOCK, foe).until_cast();
    s.advance(ms(150));
    let l25_dmg = s
        .events_for(foe)
        .since(m_l25)
        .damaged(foe)
        .by(Inflictor::Ability(Ab::ETHER_SHOCK))
        .amounts();
    assert_eq!(
        l25_dmg,
        [417],
        "L25 +250 Ether Shock deals 417 through 27% MR"
    );

    // Linken's Sphere blocks primary target cast.
    s.hero(foe).item("item_sphere").set_pools(100, 100);
    s.hero(ss).refresh_hero(true, true);
    let hp_blk = s.view(foe).hp;
    s.hero(ss).cast_on(Ab::ETHER_SHOCK, foe).until_cast();
    s.advance(ms(150));
    assert_eq!(s.view(foe).hp, hp_blk, "Linken's blocks Ether Shock");
}

#[test]
fn hex_disables_strong_dispellable_l15_break_and_destroys_illusions() {
    let dry_ground = Vec2::from_ints(9000, 9000);
    let (mut s, [ss, foe, abaddon]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_SHAMAN)
                .at(dry_ground)
                .level(15)
                .learn(Ab::SHADOW_SHAMAN_VOODOO, 4),
            SeatSpec::dire(HeroId::PUDGE)
                .at(dry_ground + Vec2::from_ints(350, 0))
                .level(15)
                .item("item_lotus_orb"),
            SeatSpec::dire(HeroId::ABADDON)
                .at(dry_ground + Vec2::from_ints(450, 0))
                .level(6)
                .learn(Ab::APHOTIC_SHIELD, 1)
                .item("item_lotus_orb"),
        ])
        .build();
    for seat in [ss, foe, abaddon] {
        s.hero(seat).control(seat, ControlKind::Disarm, secs(20.0));
    }

    s.hero(ss)
        .cast_on(Ab::SHADOW_SHAMAN_VOODOO, foe)
        .until_cast();
    assert!(s.view(foe).has_status(StatusFlags::HEXED));
    assert!(s.view(foe).has_status(StatusFlags::SILENCED));
    assert!(s.view(foe).has_status(StatusFlags::DISARMED));
    assert!(!s.view(foe).has_status(StatusFlags::BROKEN));
    assert_eq!(s.view(foe).move_speed.to_int(), 100);

    // Basic dispel (ally Lotus Orb) does NOT remove Hex; Strong dispel (Aphotic Shield) DOES.
    s.hero(abaddon)
        .use_item_on("item_lotus_orb", foe)
        .until_cast();
    s.advance(ms(50));
    assert!(
        s.view(foe).has_status(StatusFlags::HEXED),
        "Basic dispel does not remove Hex"
    );
    s.hero(abaddon)
        .cast_on(Ab::APHOTIC_SHIELD, foe)
        .until_cast();
    s.advance(ms(50));
    assert!(
        !s.view(foe).has_status(StatusFlags::HEXED),
        "Strong dispel removes Hex"
    );

    // L15L talent makes Hex apply Break (also surviving basic dispel, removed by strong dispel).
    s.hero(ss)
        .talent("special_bonus_unique_shadow_shaman_7")
        .refresh_hero(true, true);
    s.hero(abaddon).refresh_hero(true, true);
    s.hero(ss)
        .cast_on(Ab::SHADOW_SHAMAN_VOODOO, foe)
        .until_cast();
    assert!(
        s.view(foe).has_status(StatusFlags::BROKEN),
        "L15L Hex breaks"
    );
    s.hero(abaddon)
        .use_item_on("item_lotus_orb", foe)
        .until_cast();
    s.advance(ms(50));
    assert!(s.view(foe).has_status(StatusFlags::BROKEN));
    s.hero(abaddon)
        .cast_on(Ab::APHOTIC_SHIELD, foe)
        .until_cast();
    s.advance(ms(50));
    assert!(!s.view(foe).has_status(StatusFlags::BROKEN));

    // Let Lotus Orb Echo Shell (6s) expire before casting Hex on the illusion.
    s.advance(secs(6.5));

    // Hex instantly destroys enemy illusions.
    s.hero(foe)
        .item("item_manta")
        .use_item("item_manta")
        .until_cast();
    s.advance(ms(250));
    s.hero(ss).refresh_hero(true, true);
    let ill_count_before = s
        .view_of(foe)
        .units()
        .filter(|u| u.team == Team::Dire && u.is_illusion)
        .count();
    assert_eq!(ill_count_before, 2, "Manta spawns 2 illusions");
    let ill_pos = s
        .view_of(foe)
        .units()
        .find(|u| u.team == Team::Dire && u.is_illusion)
        .expect("Manta illusion")
        .pos;
    let ill_id_for_ss = s
        .view_of(ss)
        .units()
        .filter(|u| u.team == Team::Dire && u.hero == Some(HeroId::PUDGE))
        .min_by_key(|u| u.pos.distance_squared(ill_pos))
        .expect("SS sees illusion")
        .id;
    s.hero(ss).cast_on(Ab::SHADOW_SHAMAN_VOODOO, ill_id_for_ss);
    s.wait_until(secs(1.5), "Hex instantly destroys enemy illusion", |s| {
        s.view_of(foe)
            .units()
            .filter(|u| u.team == Team::Dire && u.is_illusion)
            .count()
            < ill_count_before
    });
}

#[test]
fn shackles_channel_total_damage_self_heal_scepter_shock_and_l20_duration() {
    let (mut s, [ss, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_SHAMAN)
                .at(HOME)
                .level(20)
                .learn(Ab::ETHER_SHOCK, 4)
                .learn(Ab::SHACKLES, 4),
            SeatSpec::dire(HeroId::PUDGE)
                .at(HOME + Vec2::from_ints(350, 0))
                .level(20),
        ])
        .build();
    s.hero(ss).control(ss, ControlKind::Disarm, secs(20.0));
    s.hero(foe).control(foe, ControlKind::Disarm, secs(20.0));
    assert_eq!(s.view(ss).ability(Ab::SHACKLES).range, Some(450));

    s.hero(ss).set_pools(45, 100);
    let ss_hp0 = s.view(ss).hp;
    let foe_hp0 = s.view(foe).hp;
    s.hero(ss).cast_on(Ab::SHACKLES, foe).until_cast();
    s.advance(secs(1.0));
    assert!(s.view(foe).is_stunned(), "Shackles stuns while channeling");
    assert!(s.view(foe).hp < foe_hp0, "Shackles deals periodic damage");
    assert!(s.view(ss).hp > ss_hp0, "Shackles self-heals Shadow Shaman");
    s.hero(ss).stop();

    // Scepter raises cast range 450 -> 600 and fires full Ether Shock (320) at nearby creep every 0.9s.
    s.hero(ss).scepter().refresh_hero(true, true);
    s.hero(foe).at(HOME + Vec2::from_ints(580, 0)).stop();
    s.advance(ms(50));
    let near_creep = s.spawn_demo_neutral_at(
        ss,
        NeutralKind::CentaurKhan,
        s.view(foe).pos + Vec2::from_ints(120, 0),
    );
    s.hero(ss).stun(near_creep, secs(10.0));
    let m_scep = s.checkpoint();
    s.hero(ss).cast_on(Ab::SHACKLES, foe).until_cast();
    assert_eq!(
        s.view(ss).pos,
        HOME,
        "Scepter Shackles casts at 580u without walking (range 600)"
    );
    s.advance(secs(1.4));
    let shock_dmg = s
        .events_for(ss)
        .since(m_scep)
        .damaged_unit(near_creep.id())
        .by(Inflictor::Ability(Ab::ETHER_SHOCK))
        .total();
    assert_eq!(
        shock_dmg, 320,
        "Scepter Shackles fires 320 Ether Shock at nearby creep"
    );
    s.hero(ss).stop();

    // Full channel total damage on 0-MR creep: L4 deals 280 over 42 beats (without L20 duration talent).
    let (mut sc, [ssc, _fc]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_SHAMAN)
                .at(HOME)
                .level(15)
                .learn(Ab::SHACKLES, 4),
            SeatSpec::dire(HeroId::PUDGE).at(HOME + Vec2::from_ints(1500, 0)),
        ])
        .build();
    sc.hero(ssc).control(ssc, ControlKind::Disarm, secs(15.0));
    let creep = sc.spawn_demo_neutral_at(
        ssc,
        NeutralKind::CentaurKhan,
        HOME + Vec2::from_ints(200, 0),
    );
    sc.hero(ssc).stun(creep, secs(10.0));
    let m_full = sc.checkpoint();
    sc.hero(ssc).cast_on(Ab::SHACKLES, creep).until_cast();
    sc.wait_for_channel_end(ssc, secs(6.0));
    let beats = sc
        .events_for(ssc)
        .since(m_full)
        .damaged_unit(creep.id())
        .by(Inflictor::Ability(Ab::SHACKLES))
        .amounts();
    assert_eq!(
        beats.len(),
        42,
        "L4 Shackles hits 42 beats over full channel"
    );
    assert!(beats.iter().all(|&x| x == 7));
    // L20R +1.5s Shackles talent extends channel past base 4.2s (>4.5s).
    sc.hero(ssc)
        .level(20)
        .talent("special_bonus_unique_shadow_shaman_2")
        .refresh_hero(true, true);
    let creep2 = sc.spawn_demo_neutral_at(
        ssc,
        NeutralKind::CentaurKhan,
        HOME + Vec2::from_ints(200, 120),
    );
    sc.hero(ssc).stun(creep2, secs(10.0));
    sc.hero(ssc).cast_on(Ab::SHACKLES, creep2).until_cast();
    sc.advance(secs(4.5));
    assert!(
        sc.view(ssc).is_channeling(),
        "L20R +1.5s talent keeps Shackles channeling past base 4.2s"
    );
}

#[test]
fn fowl_play_innate_prevents_lethal_spawns_two_chickens_respects_break_and_resets_on_respawn() {
    let (mut s, [ss, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_SHAMAN).at(HOME).level(6),
            SeatSpec::dire(HeroId::LION)
                .at(HOME + Vec2::from_ints(350, 0))
                .level(6)
                .learn(Ab::FINGER_OF_DEATH, 1),
        ])
        .build();
    s.hero(ss).control(ss, ControlKind::Disarm, secs(15.0));
    s.hero(foe).control(foe, ControlKind::Disarm, secs(15.0));
    s.hero(ss).set_pools(10, 100);
    s.hero(foe).stun(ss, secs(5.0));

    s.hero(foe).cast_on(Ab::FINGER_OF_DEATH, ss).until_cast();
    s.advance(ms(400));
    assert!(s.try_view(ss).is_some(), "Fowl Play prevents lethal damage");
    assert_eq!(s.view(ss).hp, 1, "Fowl Play leaves hero at 1 HP");
    assert!(!s.view(ss).is_stunned(), "Fowl Play strong dispels stun");
    assert!(
        s.view(ss).has_status(StatusFlags::HEXED),
        "Fowl Play hexes self"
    );
    assert!(s.view(ss).has_effect(Ef::FOWL_PLAY_DAMAGE_REDUCTION));
    let chickens: Vec<_> = s
        .view_of(ss)
        .units()
        .filter(|u| u.team == Team::Radiant && u.is_illusion)
        .collect();
    assert_eq!(chickens.len(), 2, "Fowl Play spawns 2 chicken illusions");
    assert!(chickens.iter().all(|c| c.has_status(StatusFlags::HEXED)));
    let fp_cd = s.view(ss).ability_cooldown_remaining(Ab::FOWL_PLAY);
    assert!(
        fp_cd >= secs(118.0) && fp_cd <= secs(120.0),
        "120s CD (got {fp_cd:?})"
    );

    s.advance(secs(3.2));
    assert_eq!(
        s.view_of(ss)
            .units()
            .filter(|u| u.team == Team::Radiant && u.is_illusion)
            .count(),
        0,
        "chicken illusions expire with hex"
    );

    s.hero(foe).refresh_hero(true, true);
    s.hero(foe).cast_on(Ab::FINGER_OF_DEATH, ss).until_cast();
    s.wait_until(secs(1.0), "lethal kills while Fowl Play on CD", |s| {
        s.try_view(ss).is_none()
    });
    s.hero(ss).respawn();
    s.advance(ms(100));
    assert_eq!(
        s.view(ss).ability_cooldown_remaining(Ab::FOWL_PLAY),
        ms(0),
        "respawn resets Fowl Play cooldown"
    );

    // Break disables Fowl Play -> lethal kills outright!
    s.hero(ss).at(HOME).set_pools(25, 100);
    s.hero(foe).refresh_hero(true, true);
    s.apply_pure_break(ss);
    s.hero(foe).cast_on(Ab::FINGER_OF_DEATH, ss).until_cast();
    s.wait_until(secs(1.0), "Break disables Fowl Play", |s| {
        s.try_view(ss).is_none()
    });
}

#[test]
fn mass_serpent_ward_ring_geometry_sync_volley_talents_split_shot_urnaconda_and_draft() {
    for toward in [
        Vec2::from_ints(300, 0),
        Vec2::from_ints(0, 300),
        Vec2::from_ints(-300, 0),
        Vec2::from_ints(0, -300),
    ] {
        let (mut sg, [ssg, _fg]) = ScenarioBuilder::new()
            .arena_defaults()
            .all_vision(true)
            .seats([
                SeatSpec::radiant(HeroId::SHADOW_SHAMAN)
                    .at(HOME)
                    .level(6)
                    .learn(Ab::MASS_SERPENT_WARD, 1),
                SeatSpec::dire(HeroId::PUDGE).at(HOME + Vec2::from_ints(1500, 0)),
            ])
            .build();
        let aim = HOME + toward;
        sg.hero(ssg)
            .cast_on(Ab::MASS_SERPENT_WARD, aim)
            .until_cast();
        sg.advance(ms(100));
        let caster_facing = sg.view(ssg).facing.brads;
        let wards: Vec<_> = sg
            .view_of(ssg)
            .units()
            .filter(|u| u.team == Team::Radiant && u.kind == UnitKind::WardCombat)
            .collect();
        assert_eq!(wards.len(), 10, "Mass Serpent Ward spawns 10 wards");
        let dir = bota_core::facing_towards(Vec2::ZERO, toward).brads;
        for w in &wards {
            let ang = bota_core::facing_towards(aim, w.pos).brads;
            let off = i32::from(ang.wrapping_sub(dir)) % 6554;
            assert!(
                off <= 8 || 6554 - off <= 8,
                "ward aligned on 36-deg ring (off={off})"
            );
            assert_eq!(w.facing.brads, caster_facing, "ward faces caster's facing");
        }
    }

    // 2. Synchronized first volley + 1.6s second volley from all 10 wards.
    let (mut sv, [ssv, fv]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_SHAMAN)
                .at(HOME)
                .level(6)
                .learn(Ab::MASS_SERPENT_WARD, 1),
            SeatSpec::dire(HeroId::PUDGE)
                .at(HOME + Vec2::from_ints(221, 36))
                .level(25),
        ])
        .build();
    sv.hero(ssv).control(ssv, ControlKind::Disarm, secs(10.0));
    sv.hero(fv).control(fv, ControlKind::Disarm, secs(10.0));
    let aim = sv.view(fv).pos;
    let m_v1 = sv.checkpoint();
    sv.hero(ssv)
        .cast_on(Ab::MASS_SERPENT_WARD, aim)
        .until_cast();
    sv.advance(secs(0.8));
    let v1_hits = sv.events_for(fv).since(m_v1).damaged(fv).count();
    assert_eq!(v1_hits, 10, "all 10 wards land first synchronized volley");
    sv.advance(secs(1.6));
    let v2_hits = sv.events_for(fv).since(m_v1).damaged(fv).count();
    assert_eq!(v2_hits, 20, "all 10 wards land second volley 1.6s later");

    // 3. L3 ward stats, 24-ward owner cap, L15R range (810), L20L HP (3 pips), L25L split-shot hitting tower, Reset teardown, Shard Urnaconda Mega Ward!
    let (mut s, [ss, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_SHAMAN)
                .at(HOME)
                .level(25)
                .learn(Ab::MASS_SERPENT_WARD, 3)
                .shard(),
            SeatSpec::dire(HeroId::PUDGE).at(HOME).level(20),
        ])
        .build();
    let (tower_id, tower_pos) = s
        .view_of(ss)
        .units()
        .filter(|u| u.team == Team::Dire && u.kind == UnitKind::Tower)
        .min_by_key(|u| u.pos.distance_squared(HOME))
        .map(|u| (u.id, u.pos))
        .expect("Dire tower");
    s.hero(ss)
        .at(tower_pos + Vec2::from_ints(-350, 0))
        .invulnerable(true)
        .control(ss, ControlKind::Disarm, secs(20.0));
    s.hero(foe)
        .at(tower_pos + Vec2::from_ints(-180, 120))
        .control(foe, ControlKind::Disarm, secs(20.0));
    s.advance(ms(100));
    let aim_base = s.view(foe).pos;
    s.hero(ss)
        .cast_on(Ab::MASS_SERPENT_WARD, aim_base)
        .until_cast();
    s.advance(ms(100));
    let base_ward = s
        .view_of(ss)
        .units()
        .find(|u| u.team == Team::Radiant && u.kind == UnitKind::WardCombat)
        .expect("ward");
    assert_eq!(base_ward.attack_damage, 120);
    assert_eq!(base_ward.max_hp, 2 * bota_core::QUARTERS_A_PIP);

    s.hero(ss)
        .talent("special_bonus_unique_shadow_shaman_8")
        .talent("special_bonus_unique_shadow_shaman_1")
        .talent("special_bonus_unique_shadow_shaman_4");
    for _ in 0..2 {
        s.hero(ss).refresh_hero(true, true);
        s.hero(ss)
            .cast_on(Ab::MASS_SERPENT_WARD, aim_base)
            .until_cast();
        s.advance(ms(100));
    }
    let wards_after: Vec<_> = s
        .view_of(ss)
        .units()
        .filter(|u| u.team == Team::Radiant && u.kind == UnitKind::WardCombat)
        .collect();
    assert!(
        wards_after.len() <= 24,
        "owner ward cap <= 24 (got {})",
        wards_after.len()
    );
    let upgraded = wards_after
        .iter()
        .find(|w| w.max_hp == 3 * bota_core::QUARTERS_A_PIP)
        .expect("L20L 3-pip ward");
    assert_eq!(upgraded.attack_range.to_int(), 810, "L15R range 810");
    let tower_hp0 = s.view_of(ss).unit(tower_id).expect("tower").hp;
    s.advance(secs(1.5));
    assert!(
        s.view_of(ss).unit(tower_id).expect("tower").hp < tower_hp0,
        "L25L Serpent Ward split-shot damages secondary enemy tower"
    );

    s.hero(ss).reset_hero();
    s.advance(ms(100));
    assert_eq!(
        s.view_of(ss)
            .units()
            .filter(|u| u.team == Team::Radiant && u.kind == UnitKind::WardCombat)
            .count(),
        0,
        "ResetHero removes all Serpent Wards"
    );

    // Urnaconda (Shard) deals 201 AoE magical dmg and spawns 1 Mega Serpent Ward (4x dmg & 4x HP).
    let (mut su, [ssu, fu]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_SHAMAN)
                .at(HOME)
                .level(12)
                .learn(Ab::MASS_SERPENT_WARD, 2)
                .shard(),
            SeatSpec::dire(HeroId::PUDGE)
                .at(HOME + Vec2::from_ints(350, 0))
                .level(1),
        ])
        .build();
    su.hero(ssu).control(ssu, ControlKind::Disarm, secs(10.0));
    su.hero(fu).control(fu, ControlKind::Disarm, secs(10.0));
    let m_urn = su.checkpoint();
    let fpos = su.view(fu).pos;
    su.hero(ssu).cast_on(Ab::URNACONDA, fpos).until_cast();
    su.advance(secs(1.0));
    let urn_dmg = su
        .events_for(fu)
        .since(m_urn)
        .damaged(fu)
        .by(Inflictor::Ability(Ab::URNACONDA))
        .amounts();
    assert_eq!(urn_dmg, [201], "Urnaconda impact deals 201 magical dmg");
    let mega: Vec<_> = su
        .view_of(ssu)
        .units()
        .filter(|u| u.team == Team::Radiant && u.kind == UnitKind::WardCombat)
        .collect();
    assert_eq!(mega.len(), 1, "Urnaconda spawns 1 Mega Serpent Ward");
    assert_eq!(mega[0].attack_damage, 340, "L2 Mega Ward 85*4 = 340 dmg");
    assert_eq!(
        mega[0].max_hp,
        8 * bota_core::QUARTERS_A_PIP,
        "Mega Ward 4x HP = 8 pips"
    );

    // Ability Draft: Ether Shock works cleanly on a non-Shadow Shaman hero body (Sven).
    let (mut sd, [sven, fd]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .ability_draft(vec![
            DraftedKit::from_picks(
                SlotId(0),
                [Ab::ETHER_SHOCK, Ab::SHADOW_SHAMAN_VOODOO, Ab::SHACKLES],
                Ab::MASS_SERPENT_WARD,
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
                .level(7)
                .learn(Ab::ETHER_SHOCK, 4),
            SeatSpec::dire(HeroId::PUDGE)
                .at(HOME + Vec2::from_ints(350, 0))
                .level(1),
        ])
        .build();
    let m_dr = sd.checkpoint();
    sd.hero(sven).cast_on(Ab::ETHER_SHOCK, fd).until_cast();
    sd.advance(ms(150));
    let dr_dmg = sd
        .events_for(fd)
        .since(m_dr)
        .damaged(fd)
        .by(Inflictor::Ability(Ab::ETHER_SHOCK))
        .amounts();
    assert_eq!(dr_dmg, [234], "drafted Ether Shock works on Sven");
}

#[test]
fn shadow_shaman_scepter_shackles_radiates_ether_shock_and_fowl_play_dies_to_scythe() {
    use bota_proto::AbilityId as Ab;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::secs;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    // 5. Shadow Shaman Scepter Shackles radiates Ether Shock around shackled target; Fowl Play does NOT stop Reaper's Scythe.
    {
        let (mut s, [ss, axe, pudge, lina]) = ScenarioBuilder::new()
            .arena_defaults()
            .all_vision(true)
            .seats([
                SeatSpec::radiant(HeroId::SHADOW_SHAMAN)
                    .at(ARENA)
                    .level(7)
                    .learn(Ab::ETHER_SHOCK, 4)
                    .learn(Ab::SHACKLES, 4)
                    .item("item_ultimate_scepter"),
                SeatSpec::dire(HeroId::AXE).at(arena_east(300)),
                SeatSpec::dire(HeroId::PUDGE).at(ARENA + Vec2::from_ints(300, 480)),
                SeatSpec::dire(HeroId::LINA).at(ARENA + Vec2::from_ints(300, -480)),
            ])
            .build();
        let m = s.checkpoint();
        s.hero(ss).cast_on(Ab::SHACKLES, axe).until_cast();
        s.advance(secs(1.9));
        assert!(
            s.events_for(ss)
                .since(m)
                .damaged(pudge)
                .by(Inflictor::Ability(Ab::ETHER_SHOCK))
                .any()
        );
        assert!(
            s.events_for(ss)
                .since(m)
                .damaged(lina)
                .by(Inflictor::Ability(Ab::ETHER_SHOCK))
                .any()
        );
    }
    {
        let (mut s, [ss, necro]) = ScenarioBuilder::new()
            .arena_defaults()
            .all_vision(true)
            .seats([
                SeatSpec::radiant(HeroId::SHADOW_SHAMAN).at(ARENA),
                SeatSpec::dire(HeroId::NECROPHOS)
                    .at(arena_east(350))
                    .level(6)
                    .learn(Ab::REAPERS_SCYTHE, 1),
            ])
            .build();
        s.hero(ss).set_pools(20, 100);
        s.hero(necro).cast_on(Ab::REAPERS_SCYTHE, ss).until_cast();
        s.advance(secs(2.6));
        assert!(
            s.player(ss).respawn_left > 0,
            "Reaper's Scythe kills through Fowl Play"
        );
    }
}

#[test]
fn shadow_shaman_fowl_play_disjoints_incoming_projectiles() {
    use bota_proto::AbilityId;
    use bota_proto::DamageKind;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::TestServer;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [ss, wk]) =
        TestServer::arena_duel_at(HeroId::SHADOW_SHAMAN, HeroId::WRAITH_KING, 1200);
    s.hero(ss)
        .at(ARENA_WEST)
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    s.hero(wk)
        .skills(&[(AbilityId::WRAITHFIRE_BLAST, 1)])
        .at(arena_east(500))
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    s.hero(wk)
        .cast_on(AbilityId::WRAITHFIRE_BLAST, ss)
        .until_cast();
    s.advance(ms(33));
    s.hero(ss).damage(1000, DamageKind::Pure);
    s.wait_for_effect(ss, EffectId::FOWL_PLAY_CHICKEN, secs(0.5));
    s.advance(secs(1.0));
    assert!(!s.view(ss).has_effect(EffectId::WRAITHFIRE_BLAST_DOT));
}

#[test]
fn shadow_shaman_scepter_shackles_on_ally_does_not_stun_or_damage_ally() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [ss, axe, sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_SHAMAN)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .scepter(),
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA_WEST + Vec2::from_ints(150, 0))
                .level(18),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(2000, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[ss, axe, sven], secs(15.0));
    s.advance(secs(2.5));

    let hp_before = s.view(axe).hp;
    s.hero(ss).cast_on(AbilityId::SHACKLES, axe).until_cast();
    s.advance(secs(1.0));
    assert!(s.view(axe).has_effect(EffectId::SHADOW_SHAMAN_SHACKLES));
    assert!(!s.view(axe).is_stunned());
    assert!(s.view(axe).hp >= hp_before);
}

#[test]
fn shadow_shaman_scepter_shackles_ether_shock_does_not_damage_the_shackled_enemy() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [ss, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_SHAMAN)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .scepter(),
            SeatSpec::dire(HeroId::AXE)
                .at(ARENA_WEST + Vec2::from_ints(150, 0))
                .level(18),
        ])
        .build();
    s.hold_and_disarm_all(&[ss, axe], secs(15.0));

    let mark = s.checkpoint();
    s.hero(ss).cast_on(AbilityId::SHACKLES, axe).until_cast();
    s.advance(secs(1.5));
    s.events_for(ss)
        .since(mark)
        .damaged(axe)
        .by(Inflictor::Ability(AbilityId::ETHER_SHOCK))
        .assert_none();
}
