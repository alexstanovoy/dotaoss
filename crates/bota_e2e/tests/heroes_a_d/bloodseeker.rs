//! End-to-end causal tests for Bloodseeker.

use bota_proto::{
    AbilityId as Ab, DamageKind, EffectId as Ef, Fixed, HeroId, Inflictor, ItemId, StatusFlags,
    TalentSlot,
};
use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, east, ms, offset, secs};

#[test]
fn bloodseeker_base_stats_sanguivore_kill_and_nearby_assist_heal_and_break() {
    let (mut s, [bs, foe, ally]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::BLOODSEEKER).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(east(ARENA_WEST, 140)),
            SeatSpec::radiant(HeroId::SVEN).at(east(ARENA_WEST, 1200)),
        ])
        .build();

    let s1 = s.view(bs);
    assert_eq!(s1.max_hp, 680);
    assert_eq!(s1.max_mana, 279);
    assert_eq!(s1.attack_damage_min, 59);
    assert_eq!(s1.attack_damage_max - s1.attack_damage_min, 6);
    assert_eq!(s1.move_speed, Fixed::from_int(290));
    assert_eq!(s1.attack_range, Fixed::from_int(150));

    // L10R (+200 HP) and L20L (+15 Agility).
    s.hero(bs).level(20);
    let (hp0, agi0) = (s.view(bs).max_hp, s.view(bs).attributes.agility);
    s.hero(bs).talent(TalentSlot(1)).talent(TalentSlot(4));
    assert_eq!(s.view(bs).max_hp, hp0 + 200);
    assert_eq!(s.view(bs).attributes.agility, agi0 + Fixed::from_int(15));

    // Sanguivore heals Bloodseeker on killing an enemy hero (30 + 30% of victim max HP at L20).
    let foe_max = s.view(foe).max_hp;
    s.set_hp(bs, 200);
    s.set_hp(foe, 1);
    s.hero(foe).hold();
    let hp_before = s.view(bs).hp;
    s.hero(bs).attack(foe);
    s.wait_for_death(foe, secs(2.0));
    let expected_heal = 30 + foe_max * 30 / 100;
    assert!(
        (s.view(bs).hp - hp_before - expected_heal).abs() <= 15,
        "Sanguivore hero kill heal ~{expected_heal}, got delta {}",
        s.view(bs).hp - hp_before
    );

    // Break disables Sanguivore kill healing.
    let (mut s2, [bs2, foe2, _breaker]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::BLOODSEEKER).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(east(ARENA_WEST, 130)),
            SeatSpec::dire(HeroId::SVEN).at(east(ARENA_WEST, 900)),
        ])
        .build();
    s2.hero(bs2).hold();
    s2.hero(foe2).hold();
    s2.apply_silver_edge_break(bs2);
    s2.set_hp(bs2, 200);
    s2.set_hp(foe2, 1);
    let hp_b = s2.view(bs2).hp;
    s2.hero(bs2).attack(foe2);
    s2.wait_for_death(foe2, secs(2.0));
    assert!(
        s2.view(bs2).hp - hp_b < 15,
        "Broken Sanguivore must not heal on kill: delta={}",
        s2.view(bs2).hp - hp_b
    );

    // Nearby enemy hero death within 300u killed by ally grants half Sanguivore heal.
    s.hero(foe)
        .respawn()
        .at(east(ARENA_WEST, 200))
        .control(foe, bota_proto::ControlKind::Disarm, secs(30.0))
        .hold();
    s.hero(bs).at(ARENA_WEST).hold();
    s.set_hp(bs, 200);
    s.set_hp(foe, 1);
    let m_assist = s.checkpoint();
    s.hero(ally).at(east(ARENA_WEST, 280)).attack(foe);
    s.wait_for_death(foe, secs(2.0));
    let expected_half = expected_heal / 2;
    let assist_heal = s.healed_on_by(bs, bs, Inflictor::Ability(Ab::SANGUIVORE), m_assist);
    assert!(
        (assist_heal - expected_half).abs() <= 5,
        "Nearby assist grants half Sanguivore heal ~{expected_half}, got {assist_heal}"
    );
}

#[test]
fn bloodseeker_bloodrage_stats_nonlethal_drain_shard_and_talents() {
    let (mut s, [bs, foe]) = TestServer::arena_duel_at(HeroId::BLOODSEEKER, HeroId::PUDGE, 150);
    s.hero(bs)
        .level(15)
        .learn(Ab::BLOODRAGE, 4)
        .item(ItemId::DAGON)
        .hold();
    s.hero(foe).item(ItemId::HEART).hold();

    let base_as = s.view(bs).attack_speed;
    let m0 = s.checkpoint();
    s.hero(bs).use_item_on(ItemId::DAGON, foe);
    s.wait_until(secs(1.0), "baseline Dagon lands", |s| {
        s.events_for(bs)
            .since(m0)
            .damaged(foe)
            .by(Inflictor::Item(ItemId::DAGON))
            .total()
            > 0
    });
    let dagon_base = s
        .events_for(bs)
        .since(m0)
        .damaged(foe)
        .by(Inflictor::Item(ItemId::DAGON))
        .total();

    s.hero(bs)
        .refresh_hero(true, true)
        .cast(Ab::BLOODRAGE)
        .until_cast();
    assert!(s.view(bs).has_effect(Ef::BLOODRAGE));
    assert_eq!(s.view(bs).attack_speed, base_as + 130);
    let m1 = s.checkpoint();
    s.hero(bs).use_item_on(ItemId::DAGON, foe);
    s.wait_until(secs(1.0), "Bloodrage-amped Dagon lands", |s| {
        s.events_for(bs)
            .since(m1)
            .damaged(foe)
            .by(Inflictor::Item(ItemId::DAGON))
            .total()
            > 0
    });
    let dagon_amped = s
        .events_for(bs)
        .since(m1)
        .damaged(foe)
        .by(Inflictor::Item(ItemId::DAGON))
        .total();
    assert!(
        dagon_amped > dagon_base + dagon_base * 18 / 100,
        "Bloodrage +24% spell amp boosts Dagon: base={dagon_base}, amped={dagon_amped}"
    );

    // Non-lethal HP drain: at 5 HP with foe away, advancing 3s never kills Bloodseeker.
    s.hero(foe).at(east(ARENA_WEST, 2000)).hold();
    s.set_hp(bs, 5);
    s.advance(secs(3.0));
    assert!(s.is_alive(bs), "Bloodrage drain is non-lethal");
    assert!(s.view(bs).hp >= 1);

    // Basic dispellable (enemy Eul's Cyclone dispels buffs; restore HP first so Eul's 50 landing damage is non-lethal).
    s.hero(bs).set_pools(100, 100);
    s.hero(foe)
        .at(east(ARENA_WEST, 250))
        .item(ItemId::CYCLONE)
        .use_item_on(ItemId::CYCLONE, bs);
    s.wait_for_effect_end(bs, Ef::BLOODRAGE, secs(1.0));
    s.wait_for_effect_end(bs, Ef::CYCLONE, secs(3.5));

    // L10L (+30 AS -> +160 AS) and L15R (-0.7% drain).
    s.hero(bs)
        .talent(TalentSlot(0))
        .talent(TalentSlot(3))
        .refresh_hero(true, true)
        .cast(Ab::BLOODRAGE)
        .until_cast();
    assert_eq!(s.view(bs).attack_speed, base_as + 160);

    // Shard (7.42a): adds 1.5% target max HP Pure damage on attack WITHOUT healing Bloodseeker.
    s.hero(bs).shard();
    s.set_hp(bs, 300);
    s.hero(foe)
        .at(east(ARENA_WEST, 130))
        .set_pools(100, 100)
        .hold();
    let hp_pre = s.view(bs).hp;
    let ms = s.checkpoint();
    s.hero(bs).attack(foe);
    s.wait_until(secs(2.0), "Shard Bloodrage attack lands", |s| {
        s.events_for(bs)
            .since(ms)
            .damaged(foe)
            .by_source_seat(bs)
            .by_attack()
            .total()
            > 0
    });
    s.hero(bs).hold();
    assert!(
        s.events_for(bs)
            .since(ms)
            .damaged(foe)
            .kind(DamageKind::Pure)
            .total()
            > 0,
        "Bloodrage Shard deals bonus Pure damage on attack"
    );
    assert_eq!(
        s.healed_on_by(bs, bs, Inflictor::Ability(Ab::BLOODRAGE), ms),
        0,
        "7.42a Bloodrage Shard must NOT heal Bloodseeker"
    );
    assert!(s.view(bs).hp <= hp_pre + 10);
}

#[test]
fn bloodseeker_blood_rite_delay_pure_damage_silence_bkb_and_talents() {
    let (mut s, [bs, foe]) = TestServer::arena_duel_at(HeroId::BLOODSEEKER, HeroId::PUDGE, 1000);
    s.hero(bs).level(25).learn(Ab::BLOOD_RITE, 4).hold();
    s.hero(foe).hold();
    let foe_pos = s.view(foe).pos;

    let m1 = s.checkpoint();
    s.hero(bs).cast_on(Ab::BLOOD_RITE, foe_pos).until_cast();
    s.advance(secs(1.2));
    assert_eq!(
        s.events_for(bs)
            .since(m1)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::BLOOD_RITE))
            .total(),
        0,
        "no Blood Rite damage halfway through delay"
    );
    assert!(!s.view(foe).is_silenced());

    s.wait_until(secs(2.5), "Blood Rite triggers", |s| {
        s.events_for(bs)
            .since(m1)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::BLOOD_RITE))
            .total()
            > 0
    });
    assert_eq!(
        s.events_for(bs)
            .since(m1)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::BLOOD_RITE))
            .total(),
        265
    );
    assert!(s.view(foe).is_silenced());

    // Basic dispel removes Silence.
    s.hero(foe)
        .item(ItemId::LOTUS_ORB)
        .use_item_on(ItemId::LOTUS_ORB, foe);
    s.wait_for_status_end(foe, StatusFlags::SILENCED, secs(1.0));

    // Debuff Immunity (BKB) blocks both non-piercing Pure damage and Silence.
    s.hero(bs).refresh_hero(true, true);
    s.hero(foe)
        .set_pools(100, 100)
        .item("item_black_king_bar")
        .use_item("item_black_king_bar");
    let m2 = s.checkpoint();
    s.hero(bs).cast_on(Ab::BLOOD_RITE, foe_pos).until_cast();
    s.advance(secs(3.2));
    assert_eq!(
        s.events_for(bs)
            .since(m2)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::BLOOD_RITE))
            .total(),
        0,
        "BKB blocks Blood Rite Pure damage"
    );
    assert!(!s.view(foe).is_silenced());

    // L15L (+100 damage -> 365) + L25R (+3s silence -> 9s).
    s.wait_for_status_end(foe, StatusFlags::DEBUFF_IMMUNE, secs(8.0));
    s.hero(bs)
        .talent(TalentSlot(2))
        .talent(TalentSlot(7))
        .refresh_hero(true, true);
    let m3 = s.checkpoint();
    s.hero(bs).cast_on(Ab::BLOOD_RITE, foe_pos).until_cast();
    s.wait_until(secs(3.5), "talented Blood Rite triggers", |s| {
        s.events_for(bs)
            .since(m3)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::BLOOD_RITE))
            .total()
            > 0
    });
    assert_eq!(
        s.events_for(bs)
            .since(m3)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::BLOOD_RITE))
            .total(),
        365
    );
    assert!(s.view(foe).is_silenced());
    let sil_dur = s.ticks_to_dur(
        s.view(foe)
            .effect(Ef::SILENCED)
            .expect("silenced")
            .ticks_total
            .expect("timed"),
    );
    assert!(
        (sil_dur.as_secs_f64() - 9.0).abs() < 0.2,
        "L25R extends Blood Rite silence to 9s, got {sil_dur:?}"
    );
}

#[test]
fn bloodseeker_thirst_scaling_uncapped_speed_vision_linger_and_break() {
    let (mut s, [bs, foe, bystander]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::BLOODSEEKER).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(east(ARENA_WEST, 1200)),
            SeatSpec::dire(HeroId::SVEN).at(east(ARENA_WEST, 1250)),
        ])
        .build();
    s.hero(bs)
        .level(25)
        .learn(Ab::THIRST, 4)
        .item(ItemId::TRAVEL_BOOTS_2)
        .talent(TalentSlot(6))
        .hold();
    s.hero(foe).hold();
    s.hero(bystander).hold();
    s.advance(ms(100));
    let full_hp_ms = s.view(bs).move_speed;
    assert!(!s.view(bs).has_effect(Ef::BLOODSEEKER_THIRST_SPEED));

    // Drop foe to 20% HP -> max Thirst (+51% MS, uncapped > 550!) + Thirst vision.
    let foe_max = s.view(foe).max_hp;
    s.set_hp(foe, foe_max * 20 / 100);
    s.advance(ms(150));
    assert!(s.view(bs).has_effect(Ef::BLOODSEEKER_THIRST_SPEED));
    assert!(s.view(foe).has_effect(Ef::BLOODSEEKER_THIRST_VISION));
    let thirst_ms = s.view(bs).move_speed;
    assert_eq!(thirst_ms, full_hp_ms.mul_ratio(151, 100));
    assert!(thirst_ms > Fixed::from_int(550));

    // Target-local true sight reveal: under fog with both foe and adjacent bystander invisible,
    // Radiant sees the low-HP foe but NOT the adjacent invisible bystander.
    s.all_vision(false);
    s.hero(bs).at(east(ARENA_WEST, -2500)).hold();
    s.hero(foe)
        .item(ItemId::SHADOW_BLADE)
        .use_item(ItemId::SHADOW_BLADE);
    s.hero(bystander)
        .item(ItemId::SHADOW_BLADE)
        .use_item(ItemId::SHADOW_BLADE);
    s.wait_until(secs(1.5), "both Dire heroes invisible", |s| {
        s.view(foe).is_invisible() && s.view(bystander).is_invisible()
    });
    assert!(
        s.view_of(bs).seat_hero(foe).is_some(),
        "Thirst must reveal marked invisible foe through fog"
    );
    assert!(
        s.view_of(bs).seat_hero(bystander).is_none(),
        "Thirst must NOT reveal adjacent invisible enemy"
    );

    // Break suppresses Thirst speed AND clears Thirst vision.
    s.all_vision(true);
    s.hero(bs).at(ARENA_WEST).hold();
    s.apply_silver_edge_break(bs);
    s.advance(ms(150));
    assert!(!s.view(bs).has_effect(Ef::BLOODSEEKER_THIRST_SPEED));
    assert!(!s.view(foe).has_effect(Ef::BLOODSEEKER_THIRST_VISION));

    // After Break ends, killing the enemy hero triggers 4s Thirst linger.
    s.wait_for_status_end(bs, StatusFlags::BROKEN, secs(5.5));
    s.set_hp(foe, 1);
    let __v1 = s.view(foe).pos;
    s.hero(bs).at(east(__v1, -120)).attack(foe);
    s.wait_for_death(foe, secs(2.0));
    s.advance(secs(0.5));
    assert!(
        s.view(bs).has_effect(Ef::BLOODSEEKER_THIRST_SPEED),
        "Thirst lingers for 4s after hero kill"
    );
}

#[test]
fn bloodseeker_rupture_initial_movement_cap_bkb_linkens_scepter_talent_and_teardown() {
    let (mut s, [bs, foe, ally_dire]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::BLOODSEEKER).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(east(ARENA_WEST, 700)),
            SeatSpec::dire(HeroId::ABADDON).at(offset(ARENA_WEST, 700, 200)),
        ])
        .build();
    s.hero(bs).level(20).learn(Ab::RUPTURE, 3).hold();
    s.hero(ally_dire)
        .level(7)
        .learn(Ab::APHOTIC_SHIELD, 4)
        .hold();
    s.hero(foe)
        .item("item_black_king_bar")
        .use_item("item_black_king_bar")
        .until_completed()
        .hold();

    // Pierces BKB: deals 10% initial current HP Pure damage + undispellable Rupture.
    let hp0 = s.view(foe).hp;
    let m0 = s.checkpoint();
    s.hero(bs).cast_on(Ab::RUPTURE, foe).until_cast();
    assert_eq!(
        s.events_for(bs)
            .since(m0)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::RUPTURE))
            .total(),
        hp0 * 10 / 100
    );
    assert!(s.view(foe).has_effect(Ef::BLOODSEEKER_RUPTURE));

    // Moving 200u deals 55% = 110 Pure on next Rupture beat; >1300u teleport deals 0.
    let p0 = s.view(foe).pos;
    let m1 = s.checkpoint();
    s.hero(foe).at(east(p0, 200));
    s.advance(secs(0.35));
    assert_eq!(
        s.events_for(bs)
            .since(m1)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::RUPTURE))
            .total(),
        110
    );
    let m2 = s.checkpoint();
    let __v1 = s.view(foe).pos;
    s.hero(foe).at(east(__v1, 2000));
    s.advance(secs(0.35));
    assert_eq!(
        s.events_for(bs)
            .since(m2)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::RUPTURE))
            .total(),
        0,
        "Rupture >1300u jump deals 0 movement damage"
    );

    // Undispellable even by Strong Dispel (Aphotic Shield) once BKB ends.
    s.wait_for_status_end(foe, StatusFlags::DEBUFF_IMMUNE, secs(10.0));
    s.hero(foe)
        .at(east(ARENA_WEST, 700))
        .set_pools(100, 100)
        .hold();
    s.hero(bs)
        .refresh_hero(true, true)
        .cast_on(Ab::RUPTURE, foe)
        .until_cast();
    s.hero(ally_dire)
        .cast_on(Ab::APHOTIC_SHIELD, foe)
        .until_cast();
    assert!(s.view(foe).has_effect(Ef::BLOODSEEKER_RUPTURE));

    // Linken's Sphere blocks Rupture.
    let (mut s2, [bs2, foe2]) = TestServer::arena_duel_at(HeroId::BLOODSEEKER, HeroId::PUDGE, 600);
    s2.hero(bs2).level(18).learn(Ab::RUPTURE, 3);
    s2.hero(foe2).item(ItemId::LINKENS_SPHERE);
    s2.hero(bs2).cast_on(Ab::RUPTURE, foe2).until_cast();
    assert!(!s2.view(foe2).has_effect(Ef::BLOODSEEKER_RUPTURE));

    // Scepter grants 2 charges + L20R (+400 cast range: 800 -> 1200 verified causally from 1100u) + ResetHero teardown.
    let (mut s3, [bs3, foe3]) = TestServer::arena_duel_at(HeroId::BLOODSEEKER, HeroId::PUDGE, 1100);
    s3.hero(bs3).level(20).learn(Ab::RUPTURE, 3).hold();
    s3.hero(foe3).hold();
    s3.hero(bs3).cast_on(Ab::RUPTURE, foe3).until_cast();
    assert!(
        s3.view(bs3).pos.x > ARENA_WEST.x,
        "without L20R talent, BS walks closer from 1100u"
    );
    s3.hero(bs3)
        .at(ARENA_WEST)
        .talent(TalentSlot(5))
        .scepter()
        .refresh_hero(true, true)
        .hold();
    s3.hero(foe3)
        .at(east(ARENA_WEST, 1100))
        .set_pools(100, 100)
        .hold();
    assert_eq!(s3.view(bs3).ability(Ab::RUPTURE).charges, 2);
    s3.hero(bs3).cast_on(Ab::RUPTURE, foe3).until_cast();
    assert_eq!(
        s3.view(bs3).pos,
        ARENA_WEST,
        "with L20R +400 range (1200u), BS casts from 1100u without moving"
    );
    assert!(s3.view(foe3).has_effect(Ef::BLOODSEEKER_RUPTURE));
    s3.advance(ms(300));
    s3.hero(bs3).cast_on(Ab::RUPTURE, foe3).until_cast();
    assert!(s3.view(foe3).has_effect(Ef::BLOODSEEKER_RUPTURE));
    s3.hero(bs3).reset_hero();
}

#[test]
fn bloodseeker_bloodrage_unamplified_hp_drain_and_no_magic_stick_proc() {
    assert!(
        !bota_core::ability_def(Ab::BLOODRAGE)
            .unwrap()
            .procs_magic_stick
    );
    let (mut s, [bs, foe]) = TestServer::arena_duel_at(HeroId::BLOODSEEKER, HeroId::PUDGE, 600);
    s.hero(bs)
        .level(25)
        .learn(Ab::BLOODRAGE, 4)
        .item(ItemId::KAYA)
        .set_pools(100, 100)
        .hold();
    s.hero(foe).item(ItemId::MAGIC_STICK).hold();

    let max_hp = s.view(bs).max_hp;
    let regen = s.view(bs).hp_regen;
    s.hero(bs).cast(Ab::BLOODRAGE).until_cast();
    assert_eq!(
        s.view(foe).item(ItemId::MAGIC_STICK).charges.unwrap_or(0),
        0,
        "Bloodrage must not proc Magic Stick"
    );

    let hp_start = s.view(bs).hp;
    s.advance(secs(2.0));
    // Unamplified 1.2%/s over 2.0s = 2.4% of max_hp, offset by 2.0s of hp_regen.
    let expected_drain = max_hp * 24 / 1000;
    let expected_regen = (regen * Fixed::from_int(2)).to_int();
    let expected_hp = hp_start - expected_drain + expected_regen;
    assert!(
        (s.view(bs).hp - expected_hp).abs() <= 4,
        "Bloodrage drain must be unamplified 1.2%/s: got {}, expected ~{expected_hp}",
        s.view(bs).hp
    );
}

#[test]
fn bloodseeker_rupture_lotus_single_reflection_and_scepter_charge_safety() {
    // 1. Scepter foe with Lotus reflects Rupture ONCE using caster's no-Scepter 10% rate.
    let (mut s, [bs, foe]) = TestServer::arena_duel_at(HeroId::BLOODSEEKER, HeroId::PUDGE, 700);
    s.hero(bs).level(18).learn(Ab::RUPTURE, 3).hold();
    s.hero(foe)
        .scepter()
        .item(ItemId::LOTUS_ORB)
        .use_item_on(ItemId::LOTUS_ORB, foe)
        .until_completed()
        .hold();
    let bs_hp0 = s.view(bs).hp;
    let mark = s.checkpoint();
    s.hero(bs).cast_on(Ab::RUPTURE, foe).until_cast();
    assert!(s.view(foe).has_effect(Ef::BLOODSEEKER_RUPTURE));
    assert!(s.view(bs).has_effect(Ef::BLOODSEEKER_RUPTURE));
    assert_eq!(
        s.events_for(bs)
            .since(mark)
            .damaged(bs)
            .by(Inflictor::Ability(Ab::RUPTURE))
            .total(),
        bs_hp0 * 10 / 100
    );

    // 2. Caster's Linken's blocks the single Lotus reflection.
    let (mut s2, [bs2, foe2]) = TestServer::arena_duel_at(HeroId::BLOODSEEKER, HeroId::PUDGE, 700);
    s2.hero(bs2)
        .level(18)
        .learn(Ab::RUPTURE, 3)
        .item(ItemId::LINKENS_SPHERE);
    s2.hero(foe2)
        .item(ItemId::LOTUS_ORB)
        .use_item_on(ItemId::LOTUS_ORB, foe2);
    s2.hero(bs2).cast_on(Ab::RUPTURE, foe2).until_cast();
    assert!(s2.view(foe2).has_effect(Ef::BLOODSEEKER_RUPTURE));
    assert!(!s2.view(bs2).has_effect(Ef::BLOODSEEKER_RUPTURE));

    // 3. Scepter Bloodseeker casting into Linken's spends 1 charge, 2nd charge immediately lands.
    let (mut s3, [bs3, foe3]) = TestServer::arena_duel_at(HeroId::BLOODSEEKER, HeroId::PUDGE, 700);
    s3.hero(bs3)
        .level(18)
        .learn(Ab::RUPTURE, 3)
        .scepter()
        .refresh_hero(true, true);
    s3.hero(foe3).item(ItemId::LINKENS_SPHERE);
    s3.hero(bs3).cast_on(Ab::RUPTURE, foe3).until_cast();
    assert!(!s3.view(foe3).has_effect(Ef::BLOODSEEKER_RUPTURE));
    s3.advance(ms(300));
    s3.hero(bs3).cast_on(Ab::RUPTURE, foe3).until_cast();
    assert!(s3.view(foe3).has_effect(Ef::BLOODSEEKER_RUPTURE));
}

#[test]
fn thirst_updates_move_speed_on_application_and_removal() {
    let (mut s, [bs, foe]) = TestServer::arena_duel_at(HeroId::BLOODSEEKER, HeroId::PUDGE, 1200);
    s.hero(bs).level(15).learn(Ab::THIRST, 4).hold();
    s.hero(foe).hold();
    let base = s.view(bs).move_speed;
    let foe_max = s.view(foe).max_hp;

    s.set_hp(foe, foe_max / 5);
    s.advance(ms(150));
    assert_eq!(s.view(bs).move_speed, base.mul_ratio(136, 100));

    s.hero(foe).set_pools(100, 100);
    s.advance(ms(150));
    assert_eq!(s.view(bs).move_speed, base);
}

#[test]
fn blood_rite_and_nethertoxin_publish_ground_zones_to_viewers() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::TestServer;
    use bota_testkit::east;
    use bota_testkit::secs;

    let (mut s, [bs, viper]) = TestServer::arena_duel_at(HeroId::BLOODSEEKER, HeroId::VIPER, 400);
    s.hero(bs).learn(AbilityId::BLOOD_RITE, 1);
    s.hero(viper).learn(AbilityId::NETHERTOXIN, 1);
    let spot = east(ARENA_WEST, 200);
    s.hero(bs).cast_on(AbilityId::BLOOD_RITE, spot);
    s.hero(viper).cast_on(AbilityId::NETHERTOXIN, spot);
    s.advance(secs(1.0));
    let abilities: Vec<_> = s
        .view_of(bs)
        .ground_zones
        .iter()
        .map(|z| z.ability)
        .collect();
    assert!(
        abilities.contains(&AbilityId::BLOOD_RITE) && abilities.contains(&AbilityId::NETHERTOXIN)
    );
}

/// Local / heroes-01 H01-053: Bloodseeker Shard Bloodrage must NOT grant heal on attack
/// (Dota 7.42a Shard deals 35 flat Pure damage only, 0 heal).
#[test]
fn bloodseeker_shard_bloodrage_does_not_heal_on_attack() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let sample = |attack: bool| {
        let (mut s, [bs, axe]) = TestServer::arena([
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

        // Keep Axe from fighting back so Bloodseeker's HP changes only from Bloodrage drain vs Shard heal.
        s.hero(axe).stun_self(secs(4.0));
        s.hero(bs).cast(AbilityId::BLOODRAGE).until_cast();
        let before = s.view(bs).hp;
        let mark = s.checkpoint();
        if attack {
            s.hero(bs).attack(axe);
        } else {
            s.hero(bs).stop();
        }
        s.advance(secs(1.5));
        if attack {
            s.events_for(axe)
                .since(mark)
                .damaged(axe)
                .by_ability(AbilityId::BLOODRAGE)
                .assert_any();
        }
        s.view(bs).hp - before
    };
    // Both paths pay the same Bloodrage drain and gain the same natural regeneration.
    assert_eq!(
        sample(true),
        sample(false),
        "Bloodrage grants no on-attack heal"
    );
}
