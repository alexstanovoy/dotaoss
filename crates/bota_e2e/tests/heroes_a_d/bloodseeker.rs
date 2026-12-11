//! End-to-end causal tests for Bloodseeker.

use bota_proto::{
    AbilityId as Ab, ControlKind, DamageKind, EffectId as Ef, HeroId, Inflictor, ItemId,
    StatusFlags, TalentSlot,
};
use bota_testkit::{ARENA_WEST, DurationExt, Seat, SeatHandle, TestServer, arena_east, east};

use super::support::{ab_dmg, cast_on_hits, duel, fx, vs_pudge, wait_ab_hits};

fn bs(dx: i32, lvl: u8, skills: &[(Ab, u8)]) -> (TestServer, [SeatHandle; 2]) {
    vs_pudge(HeroId::BLOODSEEKER, dx, lvl, skills)
}

#[test]
fn bloodseeker_base_stats_sanguivore_kill_and_nearby_assist_heal_and_break() {
    let (mut s, [b, foe, ally]) = TestServer::arena([
        Seat::rad(HeroId::BLOODSEEKER),
        Seat::dire(HeroId::PUDGE).east(140),
        Seat::rad(HeroId::SVEN).east(1200),
    ])
    .build();
    let v = s.view(b);
    assert_eq!(
        (
            v.max_hp,
            v.max_mana,
            v.attack_damage_min,
            v.attack_damage_max - v.attack_damage_min,
            v.move_speed,
            v.attack_range
        ),
        (680, 279, 59, 6, fx(290), fx(150))
    );

    // L10R (+200 HP) and L20L (+15 Agility).
    s.hero(b).level(20);
    let (hp0, agi0) = (s.view(b).max_hp, s.view(b).attributes.agility);
    s.hero(b).talent(TalentSlot(1)).talent(TalentSlot(4));
    assert_eq!(
        (s.view(b).max_hp, s.view(b).attributes.agility),
        (hp0 + 200, agi0 + fx(15))
    );

    // Sanguivore heals 30 + 30% victim max HP on hero kill.
    let fmax = s.view(foe).max_hp;
    s.set_hp(b, 200);
    s.set_hp(foe, 1);
    s.hero(foe).hold();
    let mark = s.checkpoint();
    let hp_pre = s.view(b).hp;
    s.hero(b).attack(foe);
    s.wait_death(foe);
    let exp = 30 + fmax * 30 / 100;
    assert_eq!(
        s.healed_on_by(b, b, Inflictor::Ability(Ab::SANGUIVORE), mark),
        exp
    );
    assert!(s.view(b).hp >= hp_pre + exp);

    // Break disables Sanguivore kill healing.
    let (mut s2, [b2, f2, _]) = TestServer::arena([
        Seat::rad(HeroId::BLOODSEEKER).held(),
        Seat::dire(HeroId::PUDGE).east(130).held(),
        Seat::dire(HeroId::SVEN).east(900),
    ])
    .build();
    s2.break_passives(b2, 4.s());
    s2.set_hp(b2, 200);
    s2.set_hp(f2, 1);
    let hpb = s2.view(b2).hp;
    s2.hero(b2).attack(f2);
    s2.wait_death(f2);
    assert!(s2.view(b2).hp - hpb < 15);

    // Nearby ally kill within 300u grants half Sanguivore heal.
    s.hero(foe)
        .respawn()
        .at(arena_east(200))
        .control(foe, ControlKind::Disarm, 30.s())
        .hold();
    s.hero(b).at(ARENA_WEST).hold();
    s.set_hp(b, 200);
    s.set_hp(foe, 1);
    let m = s.checkpoint();
    s.hero(ally).at(arena_east(280)).attack(foe);
    s.wait_death(foe);
    assert_eq!(
        s.healed_on_by(b, b, Inflictor::Ability(Ab::SANGUIVORE), m),
        exp / 2
    );
}

#[test]
fn bloodseeker_bloodrage_stats_nonlethal_drain_shard_and_talents() {
    let (mut s, [b, foe]) = bs(150, 15, &[(Ab::BLOODRAGE, 4)]);
    s.hero(b).item(ItemId::DAGON);
    s.hero(foe).item(ItemId::HEART);
    let as0 = s.view(b).attack_speed;
    let d0 = s
        .hero(b)
        .use_item_on(ItemId::DAGON, foe)
        .until_hit_on(foe)
        .damage_on(foe);

    s.hero(b)
        .refresh_hero(true, true)
        .cast(Ab::BLOODRAGE)
        .until_cast();
    s.expect_effect(b, Ef::BLOODRAGE);
    assert_eq!(s.view(b).attack_speed, as0 + 130);
    let d1 = s
        .hero(b)
        .use_item_on(ItemId::DAGON, foe)
        .until_hit_on(foe)
        .damage_on(foe);
    assert!(d1 > d0 + d0 * 18 / 100);

    // Non-lethal HP drain & basic dispellable by enemy Eul's.
    s.hero(foe).at(arena_east(2000)).hold();
    s.set_hp(b, 5);
    s.advance(3.s());
    assert!(s.is_alive(b) && s.view(b).hp >= 1);

    s.hero(b).set_pools(100, 100);
    s.hero(foe)
        .at(arena_east(250))
        .item(ItemId::CYCLONE)
        .use_item_on(ItemId::CYCLONE, b);
    s.wait_effect_end(b, Ef::BLOODRAGE);
    s.wait_effect_end(b, Ef::CYCLONE);

    // L10L (+30 AS -> +160) & L15R (-0.7% drain) & Shard (bonus Pure dmg without healing).
    s.hero(b)
        .talent(TalentSlot(0))
        .talent(TalentSlot(3))
        .refresh_hero(true, true)
        .cast(Ab::BLOODRAGE)
        .until_cast();
    assert_eq!(s.view(b).attack_speed, as0 + 160);
    s.hero(b).shard();
    s.set_hp(b, 300);
    s.hero(foe).at(arena_east(130)).set_pools(100, 100).hold();
    let (hp0, m) = (s.view(b).hp, s.checkpoint());
    s.hero(b).attack(foe).until_hit_on(foe);
    s.hero(b).hold();
    assert!(
        s.events_for(b)
            .since(m)
            .damaged(foe)
            .kind(DamageKind::Pure)
            .total()
            > 0
    );
    assert_eq!(
        s.healed_on_by(b, b, Inflictor::Ability(Ab::BLOODRAGE), m),
        0
    );
    assert!(s.view(b).hp <= hp0 + 10);
}

#[test]
fn bloodseeker_blood_rite_delay_pure_damage_silence_bkb_and_talents() {
    let (mut s, [b, foe]) = bs(1000, 25, &[(Ab::BLOOD_RITE, 4)]);
    let fpos = s.view(foe).pos;
    let m1 = s.checkpoint();
    s.hero(b).cast_on(Ab::BLOOD_RITE, fpos).until_cast();
    s.advance(1.2.s());
    assert_eq!(ab_dmg(&s, b, m1, foe, Ab::BLOOD_RITE), 0);
    assert!(!s.view(foe).is_silenced());
    assert_eq!(
        wait_ab_hits(&mut s, b, m1, foe, Ab::BLOOD_RITE, 2.5.s()),
        [265]
    );
    assert!(s.view(foe).is_silenced());

    s.activate_lotus(foe);
    s.wait_status_end(foe, StatusFlags::SILENCED);

    // BKB blocks non-piercing Pure damage & Silence.
    s.hero(b).refresh_hero(true, true);
    s.hero(foe).set_pools(100, 100);
    s.activate_bkb(foe);
    let mb = s.checkpoint();
    s.hero(b).cast_on(Ab::BLOOD_RITE, fpos).until_cast();
    s.advance(3.2.s());
    assert_eq!(ab_dmg(&s, b, mb, foe, Ab::BLOOD_RITE), 0);
    assert!(!s.view(foe).is_silenced());

    // L15L (+100 dmg -> 365) + L25R (+3s silence -> 9s).
    s.wait_status_end(foe, StatusFlags::DEBUFF_IMMUNE);
    s.hero(b)
        .talent(TalentSlot(2))
        .talent(TalentSlot(7))
        .refresh_hero(true, true);
    assert_eq!(
        s.hero(b)
            .cast_on(Ab::BLOOD_RITE, fpos)
            .until_hit_on(foe)
            .amounts_on(foe),
        [365]
    );
    assert!(s.view(foe).is_silenced());
    assert!(
        (s.view(foe)
            .effect_duration(Ef::SILENCED)
            .unwrap()
            .as_secs_f64()
            - 9.0)
            .abs()
            < 0.2
    );
}

#[test]
fn bloodseeker_thirst_scaling_uncapped_speed_vision_linger_and_break() {
    let (mut s, [b, foe, byst]) = TestServer::arena([
        Seat::rad(HeroId::BLOODSEEKER)
            .level(25)
            .learn(Ab::THIRST, 4)
            .item(ItemId::TRAVEL_BOOTS_2)
            .talent(TalentSlot(6))
            .held(),
        Seat::dire(HeroId::PUDGE).east(1200).held(),
        Seat::dire(HeroId::SVEN).east(1250).held(),
    ])
    .build();
    s.advance(100.ms());
    let ms0 = s.view(b).move_speed;
    s.expect_no_effect(b, Ef::BLOODSEEKER_THIRST_SPEED);

    let fmax = s.view(foe).max_hp;
    s.set_hp(foe, fmax * 20 / 100);
    s.wait_effect(b, Ef::BLOODSEEKER_THIRST_SPEED);
    s.expect_effect(foe, Ef::BLOODSEEKER_THIRST_VISION);
    let ms1 = s.view(b).move_speed;
    assert!(ms1 == ms0.mul_ratio(151, 100) && ms1 > fx(550));

    // Reveals marked invisible foe through fog, NOT adjacent invisible bystander.
    s.all_vision(false);
    s.hero(b).at(arena_east(-2500)).hold();
    for seat in [foe, byst] {
        s.hero(seat)
            .item(ItemId::SHADOW_BLADE)
            .use_item(ItemId::SHADOW_BLADE);
    }
    s.wait_until(1.5.s(), "both invisible", |s| {
        s.view(foe).is_invisible() && s.view(byst).is_invisible()
    });
    assert!(s.view_of(b).seat_hero(foe).is_some() && s.view_of(b).seat_hero(byst).is_none());

    // Break suppresses Thirst speed & vision; killing enemy triggers 4s linger after Break ends.
    s.all_vision(true);
    s.hero(b).at(ARENA_WEST).hold();
    s.break_passives(b, 4.s());
    s.wait_effect_end(b, Ef::BLOODSEEKER_THIRST_SPEED);
    s.expect_no_effect(foe, Ef::BLOODSEEKER_THIRST_VISION);

    s.wait_status_end(b, StatusFlags::BROKEN);
    s.set_hp(foe, 1);
    let fpos = s.view(foe).pos;
    s.hero(b).at(east(fpos, -120)).attack(foe);
    s.wait_death(foe);
    s.advance(0.5.s());
    s.expect_effect(b, Ef::BLOODSEEKER_THIRST_SPEED);
}

#[test]
fn bloodseeker_rupture_pierces_bkb_damages_movement_caps_jump_and_is_undispellable() {
    let (mut s, [b, foe, dire_ab]) = TestServer::arena([
        Seat::rad(HeroId::BLOODSEEKER)
            .level(20)
            .learn(Ab::RUPTURE, 3)
            .held(),
        Seat::dire(HeroId::PUDGE).east(700).held(),
        Seat::dire(HeroId::ABADDON)
            .offset(700, 200)
            .level(7)
            .learn(Ab::APHOTIC_SHIELD, 4)
            .held(),
    ])
    .build();
    s.activate_bkb(foe);
    s.hero(foe).hold();

    let hp0 = s.view(foe).hp;
    assert_eq!(
        cast_on_hits(&mut s, b, Ab::RUPTURE, foe, foe),
        [hp0 * 10 / 100]
    );
    s.expect_effect(foe, Ef::BLOODSEEKER_RUPTURE);

    // 200u move -> 110 Pure; >1300u jump -> 0.
    let (p0, m1) = (s.view(foe).pos, s.checkpoint());
    s.hero(foe).at(east(p0, 200));
    s.advance(0.35.s());
    assert_eq!(ab_dmg(&s, b, m1, foe, Ab::RUPTURE), 110);

    let (p1, m2) = (s.view(foe).pos, s.checkpoint());
    s.hero(foe).at(east(p1, 2000));
    s.advance(0.35.s());
    assert_eq!(ab_dmg(&s, b, m2, foe, Ab::RUPTURE), 0);

    // Undispellable by Strong Dispel (Aphotic Shield).
    s.wait_status_end(foe, StatusFlags::DEBUFF_IMMUNE);
    s.hero(foe).at(arena_east(700)).set_pools(100, 100).hold();
    s.hero(b)
        .refresh_hero(true, true)
        .cast_on(Ab::RUPTURE, foe)
        .until_cast();
    s.hero(dire_ab)
        .cast_on(Ab::APHOTIC_SHIELD, foe)
        .until_cast();
    s.expect_effect(foe, Ef::BLOODSEEKER_RUPTURE);
}

#[test]
fn bloodseeker_rupture_is_blocked_by_linkens_sphere() {
    let (mut s, [b, foe]) = bs(600, 18, &[(Ab::RUPTURE, 3)]);
    s.hero(foe).item(ItemId::LINKENS_SPHERE);
    s.hero(b).cast_on(Ab::RUPTURE, foe).until_cast();
    s.expect_no_effect(foe, Ef::BLOODSEEKER_RUPTURE);
}

#[test]
fn bloodseeker_rupture_scepter_charges_l20_range_and_reset_teardown() {
    let (mut s, [b, foe]) = bs(1100, 20, &[(Ab::RUPTURE, 3)]);
    s.hero(b).cast_on(Ab::RUPTURE, foe).until_cast();
    assert!(s.view(b).pos.x > ARENA_WEST.x);

    s.hero(b)
        .at(ARENA_WEST)
        .talent(TalentSlot(5))
        .scepter()
        .refresh_hero(true, true)
        .hold();
    s.hero(foe).at(arena_east(1100)).set_pools(100, 100).hold();
    assert_eq!(s.view(b).ability(Ab::RUPTURE).charges, 2);
    s.hero(b).cast_on(Ab::RUPTURE, foe).until_cast();
    assert_eq!(s.view(b).pos, ARENA_WEST);
    s.expect_effect(foe, Ef::BLOODSEEKER_RUPTURE);
    s.advance(300.ms());
    s.hero(b).cast_on(Ab::RUPTURE, foe).until_cast();
    s.expect_effect(foe, Ef::BLOODSEEKER_RUPTURE);
    s.hero(b).reset_hero();
}

#[test]
fn bloodseeker_bloodrage_unamplified_hp_drain_and_no_magic_stick_proc() {
    assert!(
        !bota_core::ability_def(Ab::BLOODRAGE)
            .unwrap()
            .procs_magic_stick
    );
    let (mut s, [b, foe]) = bs(600, 25, &[(Ab::BLOODRAGE, 4)]);
    s.hero(b).item(ItemId::KAYA).set_pools(100, 100);
    s.hero(foe).item(ItemId::MAGIC_STICK);
    let (max_hp, reg) = (s.view(b).max_hp, s.view(b).hp_regen);
    s.hero(b).cast(Ab::BLOODRAGE).until_cast();
    assert_eq!(
        s.view(foe).item(ItemId::MAGIC_STICK).charges.unwrap_or(0),
        0
    );

    let hp0 = s.view(b).hp;
    s.advance(2.s());
    let exp = hp0 - max_hp * 24 / 1000 + (reg * fx(2)).to_int();
    assert_eq!(s.view(b).hp, exp);
}

#[test]
fn bloodseeker_rupture_lotus_reflects_once_at_casters_rate() {
    let (mut s, [b, foe]) = bs(700, 18, &[(Ab::RUPTURE, 3)]);
    s.hero(foe).scepter();
    s.activate_lotus(foe);
    s.hero(foe).hold();
    let hp0 = s.view(b).hp;
    assert_eq!(
        cast_on_hits(&mut s, b, Ab::RUPTURE, foe, b),
        [hp0 * 10 / 100]
    );
    s.expect_effect(foe, Ef::BLOODSEEKER_RUPTURE);
    s.expect_effect(b, Ef::BLOODSEEKER_RUPTURE);
}

#[test]
fn bloodseeker_rupture_linkens_blocks_lotus_reflection() {
    let (mut s, [b, foe]) = bs(700, 18, &[(Ab::RUPTURE, 3)]);
    s.hero(b).item(ItemId::LINKENS_SPHERE);
    s.activate_lotus(foe);
    s.hero(b).cast_on(Ab::RUPTURE, foe).until_cast();
    s.expect_effect(foe, Ef::BLOODSEEKER_RUPTURE);
    s.expect_no_effect(b, Ef::BLOODSEEKER_RUPTURE);
}

#[test]
fn bloodseeker_rupture_scepter_spends_one_charge_into_linkens_then_lands() {
    let (mut s, [b, foe]) = bs(700, 18, &[(Ab::RUPTURE, 3)]);
    s.hero(b).scepter().refresh_hero(true, true);
    s.hero(foe).item(ItemId::LINKENS_SPHERE);
    s.hero(b).cast_on(Ab::RUPTURE, foe).until_cast();
    s.expect_no_effect(foe, Ef::BLOODSEEKER_RUPTURE);
    s.advance(300.ms());
    s.hero(b).cast_on(Ab::RUPTURE, foe).until_cast();
    s.expect_effect(foe, Ef::BLOODSEEKER_RUPTURE);
}

#[test]
fn thirst_updates_move_speed_on_application_and_removal() {
    let (mut s, [b, foe]) = bs(1200, 15, &[(Ab::THIRST, 4)]);
    let (base, fmax) = (s.view(b).move_speed, s.view(foe).max_hp);
    s.set_hp(foe, fmax / 5);
    s.wait_effect(b, Ef::BLOODSEEKER_THIRST_SPEED);
    assert_eq!(s.view(b).move_speed, base.mul_ratio(136, 100));
    s.hero(foe).set_pools(100, 100);
    s.wait_effect_end(b, Ef::BLOODSEEKER_THIRST_SPEED);
    assert_eq!(s.view(b).move_speed, base);
}

#[test]
fn blood_rite_and_nethertoxin_publish_ground_zones_to_viewers() {
    let (mut s, [b, viper]) = duel(
        HeroId::BLOODSEEKER,
        HeroId::VIPER,
        400,
        1,
        &[(Ab::BLOOD_RITE, 1)],
    );
    s.hero(viper).learn(Ab::NETHERTOXIN, 1);
    let spot = arena_east(200);
    s.hero(b).cast_on(Ab::BLOOD_RITE, spot);
    s.hero(viper).cast_on(Ab::NETHERTOXIN, spot);
    s.wait_until(1.5.s(), "both ground zones visible", |s| {
        let z = &s.view_of(b).ground_zones;
        z.iter().any(|g| g.ability == Ab::BLOOD_RITE)
            && z.iter().any(|g| g.ability == Ab::NETHERTOXIN)
    });
}

#[test]
fn bloodseeker_shard_bloodrage_does_not_heal_on_attack() {
    let sample = |attack: bool| {
        let (mut s, [b, axe]) = TestServer::arena([
            Seat::rad(HeroId::BLOODSEEKER)
                .level(13)
                .max_abilities()
                .shard()
                .pools(40, 100),
            Seat::dire(HeroId::AXE)
                .east(250)
                .level(13)
                .max_abilities()
                .items([ItemId::HEART; 2]),
        ])
        .build();
        s.hero(axe).stun_self(4.s());
        s.hero(b).cast(Ab::BLOODRAGE).until_cast();
        let (hp0, m) = (s.view(b).hp, s.checkpoint());
        if attack {
            s.hero(b).attack(axe);
        } else {
            s.hero(b).stop();
        }
        s.advance(1.5.s());
        if attack {
            assert!(ab_dmg(&s, axe, m, axe, Ab::BLOODRAGE) > 0);
        }
        s.view(b).hp - hp0
    };
    assert_eq!(sample(true), sample(false));
}
