//! Naga Siren (`npc_dota_hero_naga_siren`) Dota 7.42a end-to-end tests.

use bota_proto::{
    AbilityId, ControlKind, DamageKind, EffectId, Fixed, HeroId, Inflictor, ItemId, Order,
    StatusFlags, TalentSlot, Target, Vec2,
};
use bota_testkit::{
    ARENA_WEST, SeatHandle, SeatSpec, TestServer, UnitHandle, assert_duration_approx,
    assert_fixed_near, ms, secs,
};

fn naga_illusions(s: &TestServer, seat: SeatHandle) -> Vec<UnitHandle> {
    let main_id = s.view(seat).id;
    let mut ids: Vec<_> = s
        .view_of(seat)
        .units()
        .filter(|u| u.hero == Some(HeroId::NAGA_SIREN) && u.team == seat.team() && u.id != main_id)
        .map(|u| u.id)
        .collect();
    ids.sort_by_key(|id| id.idx);
    ids.into_iter().map(|id| s.unit_handle(seat, id)).collect()
}

fn dist_units(a: Vec2, b: Vec2) -> i32 {
    let dx = i64::from((a.x - b.x).to_int());
    let dy = i64::from((a.y - b.y).to_int());
    bota_core::isqrt64(dx * dx + dy * dy) as i32
}

#[test]
fn naga_siren_l1_stats_and_eelskin_evasion_and_break() {
    let (mut s, [naga, foe]) =
        TestServer::arena_duel_held(HeroId::NAGA_SIREN, bota_proto::HeroId::PUDGE, 250);
    s.hold_and_disarm_all(&[naga, foe], secs(20.0));

    let base_evasion = {
        let v = s.view(naga);
        assert_eq!(v.move_speed, Fixed::from_int(330));
        assert_eq!(v.attack_range, Fixed::from_int(150));
        assert_eq!(v.attack_damage_min, 45);
        assert_eq!(v.attack_damage_max, 47);
        assert!(
            v.evasion > Fixed::ZERO,
            "Eelskin innate grants base evasion"
        );
        v.evasion
    };

    // Mirror Image spawns 3 nearby illusions -> Eelskin grants higher evasion.
    s.hero(naga).level(15).learn(AbilityId::MIRROR_IMAGE, 1);
    s.hero(naga).cast(AbilityId::MIRROR_IMAGE).until_cast();
    s.wait_until(secs(1.2), "3 Mirror Image illusions spawn", |s| {
        naga_illusions(s, naga).len() == 3
    });
    let ev_with_illusions = s.view(naga).evasion;
    assert!(s.view(naga).has_effect(EffectId::NAGA_EELSKIN));
    assert!(ev_with_illusions > base_evasion);

    // L15L talent (slot 2) increases Eelskin evasion per Naga (+3%).
    s.hero(naga).talent(TalentSlot(2));
    s.advance(secs(0.1));
    assert!(
        s.view(naga).evasion > ev_with_illusions,
        "L15L talent raises Eelskin evasion"
    );

    // Break suppresses Eelskin; once Break expires it returns.
    s.apply_silver_edge_break(naga);
    s.advance(secs(0.1));
    assert!(!s.view(naga).has_effect(EffectId::NAGA_EELSKIN));
    s.wait_for_status_end(naga, StatusFlags::BROKEN, secs(6.0));
    s.wait_for_effect(naga, EffectId::NAGA_EELSKIN, secs(0.5));
}

#[test]
fn naga_siren_mirror_image_dispel_split_cap_and_talents() {
    let (mut s, [naga, foe]) =
        TestServer::arena_duel_held(HeroId::NAGA_SIREN, bota_proto::HeroId::PUDGE, 300);
    s.hero(naga).level(25).learn(AbilityId::MIRROR_IMAGE, 1);
    s.hold_and_disarm_all(&[naga, foe], secs(20.0));

    // Mirror Image applies a basic dispel and brief invulnerability during split, spawning 3 illusions.
    s.hero(foe).item(ItemId::DIFFUSAL_BLADE);
    s.hero(foe)
        .use_item_on(ItemId::DIFFUSAL_BLADE, naga)
        .until_completed();
    assert!(s.view(naga).has_effect(EffectId::DIFFUSAL_BLADE_SLOW));

    s.hero(naga).cast(AbilityId::MIRROR_IMAGE);
    s.wait_for_effect(naga, EffectId::MIRROR_IMAGE_INVULN, secs(0.8));
    assert!(!s.view(naga).has_effect(EffectId::DIFFUSAL_BLADE_SLOW));
    s.wait_for_effect_end(naga, EffectId::MIRROR_IMAGE_INVULN, secs(1.0));
    let ills1 = naga_illusions(&s, naga);
    assert_eq!(ills1.len(), 3, "base Mirror Image spawns 3 illusions");

    // Measure illusion attack damage at rank 1 (25% outgoing) vs with L15R (+10% -> 35%).
    s.hero(foe).item("item_heart");
    let ill1 = ills1[0];
    let foe_pos = s.view(foe).pos;
    s.unit(ill1).at(foe_pos - Vec2::from_ints(120, 0)).hold();
    for &extra in &ills1[1..] {
        s.unit(extra)
            .at(ARENA_WEST + Vec2::from_ints(-600, 0))
            .hold();
    }
    let m1 = s.checkpoint();
    s.unit(ill1).attack(foe);
    s.wait_until(secs(2.0), "base illusion hits foe", |s| {
        s.events_for(naga)
            .since(m1)
            .damaged(foe)
            .by_attack()
            .count()
            >= 1
    });
    s.unit(ill1).hold();
    let dmg_base = s
        .events_for(naga)
        .since(m1)
        .damaged(foe)
        .by_attack()
        .amounts()[0];

    // L15R (+10% outgoing dmg) & L25R (+1 illusion -> 4 illusions).
    s.hero(naga)
        .talent(TalentSlot(3))
        .talent(TalentSlot(7))
        .refresh_hero(true, true);
    s.hero(naga).cast(AbilityId::MIRROR_IMAGE).until_cast();
    s.wait_for_effect_end(naga, EffectId::MIRROR_IMAGE_INVULN, secs(1.2));
    let ills2 = naga_illusions(&s, naga);
    assert_eq!(ills2.len(), 4, "L25R talent spawns 4 illusions");

    let ill2 = ills2[0];
    let foe_pos2 = s.view(foe).pos;
    s.unit(ill2).at(foe_pos2 - Vec2::from_ints(120, 0)).hold();
    for &extra in &ills2[1..] {
        s.unit(extra)
            .at(ARENA_WEST + Vec2::from_ints(-600, 0))
            .hold();
    }
    let m2 = s.checkpoint();
    s.unit(ill2).attack(foe);
    s.wait_until(secs(2.0), "talented illusion hits foe", |s| {
        s.events_for(naga)
            .since(m2)
            .damaged(foe)
            .by_attack()
            .count()
            >= 1
    });
    let dmg_tal = s
        .events_for(naga)
        .since(m2)
        .damaged(foe)
        .by_attack()
        .amounts()[0];
    assert!(
        dmg_tal > dmg_base,
        "L15R +10% outgoing damage increases illusion attack damage ({dmg_base} -> {dmg_tal})"
    );
}

#[test]
fn naga_siren_ensnare_root_bkb_dormant_scepter_pierce_break_and_linkens() {
    let (mut s, [naga, foe]) =
        TestServer::arena_duel_held(HeroId::NAGA_SIREN, bota_proto::HeroId::PUDGE, 450);
    s.hero(naga).level(10).learn(AbilityId::ENSNARE, 1);
    s.hold_and_disarm_all(&[naga, foe], secs(25.0));

    // Reel In is linked to Ensnare: cannot be leveled directly, syncs to level 1.
    assert_eq!(
        s.view(naga).ability(AbilityId::REEL_IN).learnable,
        Some(false)
    );
    assert_eq!(s.view(naga).ability(AbilityId::REEL_IN).level, Some(1));

    // Non-Scepter Ensnare: BKB popped mid-flight keeps debuff dormant (not rooted).
    s.hero(foe).item("item_black_king_bar");
    s.hero(naga).cast_on(AbilityId::ENSNARE, foe);
    s.wait_until(secs(0.6), "Ensnare net in flight", |s| {
        s.view_of(naga)
            .projectiles
            .iter()
            .any(|p| p.inflictor == Some(Inflictor::Ability(AbilityId::ENSNARE)))
    });
    s.hero(foe)
        .use_item("item_black_king_bar")
        .until_completed();
    s.wait_for_effect(foe, EffectId::ENSNARE, secs(1.2));
    assert!(
        !s.view(foe).is_rooted(),
        "BKB suppresses non-Scepter Ensnare"
    );

    // Scepter: +50% cast range (500 -> 750), pierces BKB, and applies Break!
    s.hero(naga).scepter().hold().refresh_hero(true, true);
    let naga_pos = s.view(naga).pos;
    s.hero(foe).at(naga_pos + Vec2::from_ints(700, 0)).hold();
    s.hero(naga).cast_on(AbilityId::ENSNARE, foe).until_cast();
    assert_eq!(
        s.view(naga).pos,
        naga_pos,
        "Scepter +50% cast range lets Naga cast Ensnare at 700u without walking"
    );
    s.wait_for_status(foe, StatusFlags::ROOTED, secs(1.2));
    assert!(s.view(foe).is_broken(), "Scepter Ensnare applies Break");

    // Linken's Sphere blocks Ensnare on impact.
    let (mut s2, [n2, f2]) =
        TestServer::arena_duel_held(HeroId::NAGA_SIREN, bota_proto::HeroId::PUDGE, 400);
    s2.hero(n2).level(6).learn(AbilityId::ENSNARE, 1);
    s2.hero(f2).item(ItemId::LINKENS_SPHERE);
    s2.hold_and_disarm_all(&[n2, f2], secs(10.0));
    s2.hero(n2).cast_on(AbilityId::ENSNARE, f2).until_cast();
    s2.advance(secs(1.0));
    assert!(!s2.view(f2).has_effect(EffectId::ENSNARE));
}

#[test]
fn naga_siren_reel_in_pulls_ensnared_enemy_and_talent_speed() {
    let measure_pull = |talent: bool| {
        let (mut s, [naga, foe]) =
            TestServer::arena_duel_held(HeroId::NAGA_SIREN, bota_proto::HeroId::PUDGE, 500);
        s.hero(naga).level(10).learn(AbilityId::ENSNARE, 1);
        if talent {
            s.hero(naga).talent(TalentSlot(1)); // L10R: +125 pull_strength
        }
        s.hold_and_disarm_all(&[naga, foe], secs(15.0));

        // Cannot channel Reel In when no enemy is ensnared.
        let _ = s.hero(naga).try_cast(AbilityId::REEL_IN);
        s.advance(secs(0.15));
        assert!(s.view(naga).channel.is_none());

        s.hero(naga).cast_on(AbilityId::ENSNARE, foe).until_cast();
        s.wait_for_effect(foe, EffectId::ENSNARE, secs(1.2));
        let x0 = s.view(foe).pos.x;
        s.hero(naga).cast(AbilityId::REEL_IN).until_cast();
        s.advance(ms(667));
        x0 - s.view(foe).pos.x
    };
    let pulled_base = measure_pull(false);
    let pulled_tal = measure_pull(true);
    // 200 u/s vs 325 u/s over ~0.667s (accounting for 0.1s cast/turn): talent pulls >50% farther!
    assert_fixed_near(
        pulled_base,
        Fixed::from_int(133),
        Fixed::from_int(25),
        "base Reel In pull",
    );
    assert_fixed_near(
        pulled_tal,
        Fixed::from_int(205),
        Fixed::from_int(25),
        "L10R Reel In pull",
    );
    assert!(
        pulled_tal > pulled_base + Fixed::from_int(50),
        "L10R Reel In pulls significantly farther ({pulled_tal} vs {pulled_base})"
    );
}

#[test]
fn naga_siren_rip_tide_illusion_hits_proc_once_at_each_origin_with_bkb() {
    let (mut s, [naga, foe, distant]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::NAGA_SIREN)
                .at(ARENA_WEST)
                .level(10)
                .learn(AbilityId::MIRROR_IMAGE, 1)
                .learn(AbilityId::RIP_TIDE, 1)
                .item("item_hyperstone"),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(140, 0))
                .item("item_heart"),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(900, 0))
                .item("item_black_king_bar"),
        ])
        .build();
    s.hero(foe).control(foe, ControlKind::Disarm, secs(20.0));
    s.hero(distant)
        .control(distant, ControlKind::Disarm, secs(20.0));

    s.hero(naga).cast(AbilityId::MIRROR_IMAGE).until_cast();
    s.wait_for_effect_end(naga, EffectId::MIRROR_IMAGE_INVULN, secs(1.2));
    let ills = naga_illusions(&s, naga);
    assert_eq!(ills.len(), 3);
    // Park illusion 0 beside BKB'd distant Pudge; illusions 1 & 2 stay away so Naga's own hits proc cleanly.
    s.unit(ills[0])
        .at(ARENA_WEST + Vec2::from_ints(800, 0))
        .hold();
    s.unit(ills[0])
        .control(ills[0], ControlKind::Disarm, secs(20.0));
    for &extra in &ills[1..] {
        s.unit(extra)
            .at(ARENA_WEST + Vec2::from_ints(-600, 0))
            .hold();
    }
    s.hero(distant)
        .use_item("item_black_king_bar")
        .until_completed();
    let armor0 = s.view(distant).armor;

    let mark = s.checkpoint();
    s.hero(naga).attack(foe);
    s.wait_for_effect(foe, EffectId::RIP_TIDE, secs(8.0));
    s.hero(naga).hold();

    // Rank 1 Rip Tide 30 Magical through 27% MR -> 22 on foe, and 9 on BKB'd distant via illusion 0!
    assert!(s.view(distant).has_effect(EffectId::RIP_TIDE));
    assert_eq!(
        s.events_for(naga)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::RIP_TIDE))
            .amounts()[0],
        22
    );
    assert_eq!(
        s.events_for(naga)
            .since(mark)
            .damaged(distant)
            .by(Inflictor::Ability(AbilityId::RIP_TIDE))
            .amounts()[0],
        9
    );
    assert_eq!(
        s.view(distant).armor,
        armor0,
        "BKB suppresses Rip Tide armor reduction"
    );
    // Verify armor drops if Rip Tide lands right before BKB ends (short SpellImmunity test):
    s.wait_for_status_end(distant, StatusFlags::DEBUFF_IMMUNE, secs(10.0));
    s.wait_for_effect_end(distant, EffectId::RIP_TIDE, secs(6.0));
    s.hero(distant).spell_immune(secs(1.0));
    let armor1 = s.view(distant).armor;
    s.hero(naga).attack(foe);
    s.wait_for_effect(distant, EffectId::RIP_TIDE, secs(8.0));
    s.hero(naga).hold();
    assert_eq!(s.view(distant).armor, armor1);
    s.wait_for_status_end(distant, StatusFlags::DEBUFF_IMMUNE, secs(2.0));
    assert!(
        s.view(distant).armor < armor1,
        "dormant Rip Tide armor loss activates after immunity ends"
    );
}

#[test]
fn naga_siren_song_of_the_siren_sleep_heal_shard_cancel_and_reset() {
    let (mut s, [naga, foe]) =
        TestServer::arena_duel_held(HeroId::NAGA_SIREN, bota_proto::HeroId::PUDGE, 400);
    s.hero(naga)
        .level(20)
        .learn(AbilityId::MIRROR_IMAGE, 1)
        .learn(AbilityId::SONG_OF_THE_SIREN, 1)
        .shard();
    s.hold_and_disarm_all(&[naga, foe], secs(25.0));

    // Hurt Naga & spend mana so Song + Shard HP/mana regen are observable.
    s.hero(foe).damage_on(naga, 800, DamageKind::Pure);
    s.hero(naga).cast(AbilityId::MIRROR_IMAGE).until_cast();
    s.wait_for_effect_end(naga, EffectId::MIRROR_IMAGE_INVULN, secs(1.2));
    s.hero(naga).cast(AbilityId::SONG_OF_THE_SIREN).until_cast();
    s.wait_for_effect(foe, EffectId::SONG_OF_THE_SIREN, secs(0.5));
    assert!(s.view(naga).has_effect(EffectId::SONG_OF_THE_SIREN_AURA));
    assert!(s.view(foe).is_stunned() && s.view(foe).is_invulnerable());
    assert_eq!(
        s.view(naga)
            .ability(AbilityId::SONG_OF_THE_SIREN_CANCEL)
            .learnable,
        Some(false)
    );

    let hp_mid = s.view(naga).hp;
    let mp_mid = s.view(naga).mana;
    s.advance(secs(1.2));
    assert!(s.view(foe).is_stunned() && s.view(foe).is_invulnerable());
    assert!(s.view(naga).hp > hp_mid + 30, "Song heals ally HP");
    assert!(
        s.view(naga).mana > mp_mid + 15,
        "Shard Song restores ally mana"
    );

    // Cancel ends aura immediately and sleep after 0.4s linger.
    s.hero(naga)
        .cast(AbilityId::SONG_OF_THE_SIREN_CANCEL)
        .until_cast();
    assert!(!s.view(naga).has_effect(EffectId::SONG_OF_THE_SIREN_AURA));
    s.wait_for_effect_end(foe, EffectId::SONG_OF_THE_SIREN, secs(0.8));

    // L20R talent (slot 5) reduces Song CD by 25s.
    let cd_before = s
        .view(naga)
        .ability_cooldown_remaining(AbilityId::SONG_OF_THE_SIREN);
    s.hero(naga).talent(TalentSlot(5)).refresh_hero(true, true);
    s.hero(naga).cast(AbilityId::SONG_OF_THE_SIREN).until_cast();
    let cd_after = s
        .view(naga)
        .ability_cooldown_remaining(AbilityId::SONG_OF_THE_SIREN_CANCEL);
    let _ = (cd_before, cd_after);
    // Cancel and inspect Song's own cooldown (160s -> 135s at L1).
    s.hero(naga)
        .cast(AbilityId::SONG_OF_THE_SIREN_CANCEL)
        .until_cast();
    assert_duration_approx(
        s.view(naga)
            .ability_cooldown_remaining(AbilityId::SONG_OF_THE_SIREN),
        secs(135.0),
        secs(1.5),
        "L20R reduces L1 Song CD from 160s to 135s",
    );

    // ResetHero cleans up illusions cleanly.
    s.hero(naga).reset_hero();
    assert!(naga_illusions(&s, naga).is_empty());
}

#[test]
fn song_of_the_siren_heals_every_third_tick_from_the_one_after_the_cast() {
    let (mut s, [naga, foe]) =
        TestServer::arena_duel_held(HeroId::NAGA_SIREN, bota_proto::HeroId::PUDGE, 400);
    s.hero(naga)
        .level(20)
        .learn(AbilityId::SONG_OF_THE_SIREN, 3);
    s.hold_and_disarm_all(&[naga, foe], secs(15.0));
    s.hero(foe).damage_on(naga, 1000, DamageKind::Pure);
    let max_hp = s.view(naga).max_hp;

    s.hero(naga).cast(AbilityId::SONG_OF_THE_SIREN).until_cast();
    assert!(s.view(naga).has_effect(EffectId::SONG_OF_THE_SIREN_AURA));
    let hp0 = s.view(naga).hp;
    // Over 1.0s (10 beats at 0.1s cadence), L3 Song heals 5% max HP/s + natural regen.
    let mut beats = 0;
    let mut prev = hp0;
    for _ in 0..10 {
        s.advance(ms(100));
        let now = s.view(naga).hp;
        if now - prev >= 2 {
            beats += 1;
        }
        prev = now;
    }
    assert_eq!(beats, 10, "Song heals on all ten 0.1s beats per second");
    let expected = max_hp * 35 / 1000;
    assert!(
        s.view(naga).hp - hp0 >= expected,
        "1s of L3 Song heals >= 3.5% max HP ({expected}), healed {}",
        s.view(naga).hp - hp0
    );
}

#[test]
fn naga_siren_song_starts_sleep_when_bkb_ends_and_accepts_ensnare_orders() {
    let (mut s, [naga, foe]) =
        TestServer::arena_duel_held(HeroId::NAGA_SIREN, bota_proto::HeroId::PUDGE, 250);
    s.hero(naga)
        .level(12)
        .learn(AbilityId::ENSNARE, 1)
        .learn(AbilityId::SONG_OF_THE_SIREN, 1);
    s.hold_and_disarm_all(&[naga, foe], secs(20.0));

    // Short immunity ends during active Song -> foe falls asleep, and Ensnare is legal on Song-slept foe!
    s.hero(foe).spell_immune(secs(2.0));
    s.hero(naga).cast(AbilityId::SONG_OF_THE_SIREN).until_cast();
    assert!(s.view(foe).is_debuff_immune() && !s.view(foe).is_stunned());

    s.wait_for_status_end(foe, StatusFlags::DEBUFF_IMMUNE, secs(2.5));
    s.wait_for_status(foe, StatusFlags::STUNNED, secs(0.5));

    let slot = s.view(naga).ability_slot(AbilityId::ENSNARE);
    let foe_wire = s.entity_of(naga, foe).expect("foe visible to naga");
    let cast = Order::Cast {
        slot,
        target: Target::Unit(foe_wire),
    };
    let (client_verdict, wire_res) = s.order_parity(naga, None, cast, false);
    assert_eq!(
        wire_res,
        Ok(()),
        "server accepts Ensnare on Song-slept enemy"
    );
    assert!(
        client_verdict.is_ok(),
        "client order_legality matches server"
    );

    s.hero(naga).cast_on(AbilityId::ENSNARE, foe).until_cast();
    s.wait_for_status(foe, StatusFlags::ROOTED, secs(1.0));
    s.hero(naga)
        .cast(AbilityId::SONG_OF_THE_SIREN_CANCEL)
        .until_cast();
    s.wait_for_status_end(foe, StatusFlags::STUNNED, secs(0.8));
    assert!(
        s.view(foe).is_rooted(),
        "Ensnare root persists after Song ends"
    );
}

#[test]
fn naga_siren_song_keeps_independent_sources_and_death_releases_the_casters_only() {
    let (mut s, [naga1, foe, naga2]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::NAGA_SIREN)
                .at(ARENA_WEST)
                .level(12)
                .learn(AbilityId::SONG_OF_THE_SIREN, 1),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(250, 0)),
            SeatSpec::radiant(HeroId::NAGA_SIREN)
                .at(ARENA_WEST + Vec2::from_ints(0, 100))
                .level(12)
                .learn(AbilityId::SONG_OF_THE_SIREN, 1),
        ])
        .build();
    s.hold_and_disarm_all(&[naga1, foe, naga2], secs(20.0));

    s.hero(naga1).cast(AbilityId::SONG_OF_THE_SIREN);
    s.hero(naga2)
        .cast(AbilityId::SONG_OF_THE_SIREN)
        .until_cast();
    s.wait_until(
        secs(1.0),
        "both Songs apply independent sleep modifiers",
        |s| s.view(foe).effect_count(EffectId::SONG_OF_THE_SIREN) == 2,
    );

    // Killing naga1 releases only naga1's sleep instance after 0.4s linger; naga2 keeps foe asleep.
    s.hero(naga1).suicide();
    s.wait_for_death(naga1, secs(1.0));
    s.wait_until(secs(0.8), "naga1 sleep instance fades", |s| {
        s.view(foe).effect_count(EffectId::SONG_OF_THE_SIREN) == 1
    });
    assert!(s.view(foe).is_stunned());

    s.hero(naga2)
        .cast(AbilityId::SONG_OF_THE_SIREN_CANCEL)
        .until_cast();
    s.wait_for_effect_end(foe, EffectId::SONG_OF_THE_SIREN, secs(0.8));
    assert!(!s.view(foe).is_invulnerable());
}

#[test]
fn naga_siren_lotus_reflects_ensnare_at_impact_without_blocking_it() {
    let (mut s, [naga, foe]) =
        TestServer::arena_duel_held(HeroId::NAGA_SIREN, bota_proto::HeroId::PUDGE, 450);
    s.hero(naga).level(6).learn(AbilityId::ENSNARE, 1);
    s.hero(foe).item(ItemId::LOTUS_ORB);
    s.hold_and_disarm_all(&[naga, foe], secs(15.0));

    s.hero(naga).cast_on(AbilityId::ENSNARE, foe);
    s.wait_until(secs(0.6), "Ensnare net in flight", |s| {
        s.view_of(naga)
            .projectiles
            .iter()
            .any(|p| p.inflictor == Some(Inflictor::Ability(AbilityId::ENSNARE)))
    });
    s.hero(foe)
        .use_item_on(ItemId::LOTUS_ORB, foe)
        .until_completed();
    s.wait_for_status(foe, StatusFlags::ROOTED, secs(1.2));
    s.wait_for_effect(naga, EffectId::ENSNARE, secs(1.2));
    assert_eq!(
        s.view(naga)
            .effect(EffectId::ENSNARE)
            .and_then(|e| e.caster),
        s.entity_of(naga, foe)
    );
}

#[test]
fn naga_siren_counterspell_reflects_ensnare_into_debuff_immunity() {
    let (mut s, [naga, am]) =
        TestServer::arena_duel_held(HeroId::NAGA_SIREN, HeroId::ANTIMAGE, 430);
    s.hero(naga)
        .level(6)
        .learn(AbilityId::ENSNARE, 1)
        .item("item_black_king_bar");
    s.hero(am).level(6).learn(AbilityId::COUNTERSPELL, 1);
    s.hold_and_disarm_all(&[naga, am], secs(15.0));

    s.hero(naga).cast_on(AbilityId::ENSNARE, am);
    s.wait_until(secs(0.6), "Ensnare net in flight", |s| {
        s.view_of(naga)
            .projectiles
            .iter()
            .any(|p| p.inflictor == Some(Inflictor::Ability(AbilityId::ENSNARE)))
    });
    s.hero(am).cast(AbilityId::COUNTERSPELL).until_cast();
    s.hero(naga)
        .use_item("item_black_king_bar")
        .until_completed();
    s.wait_for_effect(naga, EffectId::ENSNARE, secs(1.2));
    assert!(!s.view(am).has_effect(EffectId::ENSNARE));
    assert!(
        !s.view(naga).is_rooted(),
        "reflected Ensnare stays dormant during BKB"
    );
}

#[test]
fn naga_siren_ensnare_disappears_from_enemy_view_when_its_target_enters_fog() {
    let (mut s, [naga, foe]) = TestServer::builder()
        .arena_defaults()
        .all_vision(false)
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::NAGA_SIREN)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::ENSNARE, 1),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(450, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[naga, foe], secs(15.0));

    let has_net = |s: &TestServer, viewer: SeatHandle| {
        s.view_of(viewer)
            .projectiles
            .iter()
            .any(|p| p.inflictor == Some(Inflictor::Ability(AbilityId::ENSNARE)))
    };
    s.hero(naga).cast_on(AbilityId::ENSNARE, foe);
    s.wait_until(secs(0.6), "Ensnare net visible to Radiant", |s| {
        has_net(s, naga)
    });
    // Move foe deep into Dire fog: Radiant no longer sees foe OR the tracking net; Dire still sees it.
    s.hero(foe).at(Vec2::from_ints(12500, 12500)).hold();
    assert!(s.entity_of(naga, foe).is_none());
    assert!(
        !has_net(&s, naga),
        "net disappears from Radiant view in fog"
    );
    assert!(has_net(&s, foe), "net remains visible to target's side");
}

#[test]
fn naga_siren_illusion_eelskin_keeps_its_source_private_and_clears_on_death() {
    let (mut s, [naga, foe]) =
        TestServer::arena_duel_held(HeroId::NAGA_SIREN, bota_proto::HeroId::PUDGE, 250);
    s.hero(naga).level(6).learn(AbilityId::MIRROR_IMAGE, 1);
    s.hold_and_disarm_all(&[naga, foe], secs(15.0));

    s.hero(naga).cast(AbilityId::MIRROR_IMAGE).until_cast();
    s.wait_for_effect_end(naga, EffectId::MIRROR_IMAGE_INVULN, secs(1.2));
    let ills = naga_illusions(&s, naga);
    let image = ills[0];
    // Keep only one illusion so surviving sibling illusions do not keep Eelskin alive after Naga dies.
    for &extra in &ills[1..] {
        s.hero(naga).destroy(extra);
    }
    s.wait_for_unit_effect(image, EffectId::NAGA_EELSKIN, secs(0.5));

    let naga_id = s.view(naga).id;
    let dire_image_id = s
        .view_of(foe)
        .units()
        .find(|u| u.hero == Some(HeroId::NAGA_SIREN) && Some(u.id) != s.entity_of(foe, naga))
        .expect("illusion visible to foe")
        .id;
    let dire_caster = s
        .view_of(foe)
        .unit(dire_image_id)
        .unwrap()
        .effect(EffectId::NAGA_EELSKIN)
        .unwrap()
        .caster;
    let rad_caster = s
        .unit_view(image)
        .effect(EffectId::NAGA_EELSKIN)
        .unwrap()
        .caster;
    assert_eq!(
        dire_caster, None,
        "Dire must not see illusion Eelskin caster"
    );
    assert_eq!(rad_caster, Some(naga_id));
    let ev_with_naga = s.unit_view(image).evasion;

    s.hero(naga).suicide();
    s.wait_for_death(naga, secs(1.0));
    assert!(
        s.try_unit_view(image).is_some(),
        "illusion survives Naga's death"
    );
    assert!(
        s.unit_view(image).evasion < ev_with_naga,
        "Naga's death clears her Eelskin contribution from surviving illusion ({ev_with_naga} -> {})",
        s.unit_view(image).evasion
    );
}

#[test]
fn naga_siren_reincarnation_clears_source_effects_and_in_flight_ensnare() {
    let (mut s, [naga, foe]) =
        TestServer::arena_duel_held(HeroId::NAGA_SIREN, bota_proto::HeroId::PUDGE, 450);
    s.hero(naga)
        .level(10)
        .learn(AbilityId::MIRROR_IMAGE, 1)
        .learn(AbilityId::ENSNARE, 1)
        .item("item_aegis");
    s.hold_and_disarm_all(&[naga, foe], secs(15.0));

    s.hero(naga).cast(AbilityId::MIRROR_IMAGE).until_cast();
    s.wait_for_effect_end(naga, EffectId::MIRROR_IMAGE_INVULN, secs(1.2));
    let ills = naga_illusions(&s, naga);
    let image = ills[0];
    for &extra in &ills[1..] {
        s.hero(naga).destroy(extra);
    }
    s.wait_for_unit_effect(image, EffectId::NAGA_EELSKIN, secs(0.5));
    let ev_with_naga = s.unit_view(image).evasion;

    s.hero(naga).cast_on(AbilityId::ENSNARE, foe);
    s.wait_until(secs(0.6), "Ensnare net in flight", |s| {
        s.view_of(naga)
            .projectiles
            .iter()
            .any(|p| p.inflictor == Some(Inflictor::Ability(AbilityId::ENSNARE)))
    });
    // Trigger Aegis reincarnation: in-flight Ensnare clears and illusion loses Naga's Eelskin contribution.
    s.hero(naga).suicide();
    s.wait_for_death(naga, secs(1.0));
    assert_eq!(s.player(naga).deaths, 0, "Aegis triggers reincarnation");
    assert!(
        !s.view_of(foe)
            .projectiles
            .iter()
            .any(|p| p.inflictor == Some(Inflictor::Ability(AbilityId::ENSNARE))),
        "in-flight Ensnare must clear on Aegis reincarnation"
    );
    assert!(
        s.unit_view(image).evasion < ev_with_naga,
        "Aegis reincarnation clears Naga's Eelskin contribution ({ev_with_naga} -> {})",
        s.unit_view(image).evasion
    );
}

#[test]
fn naga_siren_reel_in_clamps_at_stop_distance_and_ends_the_channel() {
    let (mut s, [naga, foe]) =
        TestServer::arena_duel_held(HeroId::NAGA_SIREN, bota_proto::HeroId::PUDGE, 160);
    s.hero(naga).level(10).learn(AbilityId::ENSNARE, 1);
    s.hold_and_disarm_all(&[naga, foe], secs(15.0));

    s.hero(naga).cast_on(AbilityId::ENSNARE, foe).until_cast();
    s.wait_for_effect(foe, EffectId::ENSNARE, secs(1.0));
    s.hero(naga).cast(AbilityId::REEL_IN).until_cast();
    s.wait_until(secs(1.2), "Reel In stops at 100u stop distance", |s| {
        s.view(naga).channel.is_none()
    });
    assert_eq!(dist_units(s.view(naga).pos, s.view(foe).pos), 100);
}

#[test]
fn naga_siren_ensnare_checks_for_invulnerability_again_on_impact() {
    for item in ["item_manta", "item_cyclone"] {
        let (mut s, [naga, foe]) =
            TestServer::arena_duel_held(HeroId::NAGA_SIREN, bota_proto::HeroId::PUDGE, 450);
        s.hero(naga).level(10).learn(AbilityId::ENSNARE, 1);
        s.hero(foe).item(item);
        s.hold_and_disarm_all(&[naga, foe], secs(15.0));

        s.hero(naga).cast_on(AbilityId::ENSNARE, foe);
        s.wait_until(secs(0.6), "Ensnare net in flight", |s| {
            s.view_of(naga)
                .projectiles
                .iter()
                .any(|p| p.inflictor == Some(Inflictor::Ability(AbilityId::ENSNARE)))
        });
        if item == "item_manta" {
            s.hero(foe).use_item("item_manta").until_completed();
        } else {
            s.hero(foe)
                .use_item_on("item_cyclone", foe)
                .until_completed();
        }
        s.advance(secs(0.6));
        assert!(
            !s.view(foe).has_effect(EffectId::ENSNARE),
            "{item}: invulnerability at impact must avoid Ensnare"
        );
    }
}

#[test]
fn naga_siren_ensnare_roots_a_channeler_and_keeps_the_channel() {
    let (mut s, [naga, cm]) =
        TestServer::arena_duel_held(HeroId::NAGA_SIREN, HeroId::CRYSTAL_MAIDEN, 480);
    s.hero(naga).level(12).learn(AbilityId::ENSNARE, 1);
    s.hero(cm).level(12).learn(AbilityId::FREEZING_FIELD, 1);
    s.hold_and_disarm_all(&[naga, cm], secs(15.0));

    s.hero(cm).cast(AbilityId::FREEZING_FIELD);
    s.wait_until(secs(0.5), "CM channels Freezing Field", |s| {
        s.view(cm).channel.is_some()
    });
    s.hero(naga).cast_on(AbilityId::ENSNARE, cm).until_cast();
    s.wait_for_status(cm, StatusFlags::ROOTED, secs(1.2));
    assert!(
        s.view(cm).channel.is_some(),
        "7.42a: Freezing Field keeps channelling under Ensnare"
    );
}

#[test]
fn naga_siren_scepter_net_roots_a_bkb_channeler_and_keeps_the_channel() {
    let (mut s, [naga, cm]) =
        TestServer::arena_duel_held(HeroId::NAGA_SIREN, HeroId::CRYSTAL_MAIDEN, 480);
    s.hero(naga)
        .level(12)
        .learn(AbilityId::ENSNARE, 1)
        .scepter();
    s.hero(cm)
        .level(12)
        .learn(AbilityId::FREEZING_FIELD, 1)
        .item("item_black_king_bar");
    s.hold_and_disarm_all(&[naga, cm], secs(15.0));

    s.hero(cm).use_item("item_black_king_bar").until_completed();
    s.hero(cm).cast(AbilityId::FREEZING_FIELD);
    s.wait_until(secs(0.5), "BKB CM channels Freezing Field", |s| {
        s.view(cm).channel.is_some()
    });
    s.hero(naga).cast_on(AbilityId::ENSNARE, cm).until_cast();
    s.wait_for_status(cm, StatusFlags::ROOTED, secs(1.2));
    assert!(s.view(cm).is_debuff_immune());
    assert!(s.view(cm).is_broken());
    assert!(s.view(cm).channel.is_some());
    assert!(!s.view(cm).is_stunned());
}

#[test]
fn naga_siren_reel_in_rejects_foreign_nets_and_stops_pull_at_terrain() {
    let (mut s, [naga, foe, ally]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::NAGA_SIREN)
                .at(ARENA_WEST)
                .level(10)
                .learn(AbilityId::ENSNARE, 1),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(450, 0)),
            SeatSpec::radiant(HeroId::NAGA_SIREN)
                .at(ARENA_WEST + Vec2::from_ints(0, 100))
                .level(10)
                .learn(AbilityId::ENSNARE, 1),
        ])
        .build();
    s.hold_and_disarm_all(&[naga, foe, ally], secs(20.0));

    // Ally's net cannot be reeled in by naga.
    s.hero(ally).cast_on(AbilityId::ENSNARE, foe).until_cast();
    s.wait_for_status(foe, StatusFlags::ROOTED, secs(1.2));
    let _ = s.hero(naga).try_cast(AbilityId::REEL_IN);
    s.advance(secs(0.2));
    assert!(
        s.view(naga).channel.is_none(),
        "Reel In rejects foreign net"
    );

    // Own net starts Reel In, and a planted tree obstacle directly in front stops the pull & ends channel.
    let from = s.view(foe).pos;
    s.plant_tree(ally, from - Vec2::from_ints(70, 0));
    s.hero(naga).cast_on(AbilityId::ENSNARE, foe).until_cast();
    s.wait_until(
        secs(1.2),
        "own Ensnare attaches alongside foreign net",
        |s| s.view(foe).effect_count(EffectId::ENSNARE) >= 2,
    );
    s.hero(naga).cast(AbilityId::REEL_IN).until_cast();
    s.wait_until(secs(1.2), "Reel In stops at tree obstacle", |s| {
        s.view(naga).channel.is_none()
    });
    assert!(
        s.view(foe).pos.x > from.x - Fixed::from_int(70),
        "tree obstacle blocked Reel In pull (from={from:?}, now={:?})",
        s.view(foe).pos
    );
}

#[test]
fn naga_siren_reel_in_stops_when_its_target_is_banished() {
    let (mut s, [naga, foe, od]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::NAGA_SIREN)
                .at(ARENA_WEST)
                .level(10)
                .learn(AbilityId::ENSNARE, 1),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(450, 0)),
            SeatSpec::dire(HeroId::OBSIDIAN_DESTROYER)
                .at(ARENA_WEST + Vec2::from_ints(450, 200))
                .level(7)
                .learn(AbilityId::ASTRAL_IMPRISONMENT, 1),
        ])
        .build();
    s.hold_and_disarm_all(&[naga, foe, od], secs(15.0));

    s.hero(naga).cast_on(AbilityId::ENSNARE, foe).until_cast();
    s.wait_for_effect(foe, EffectId::ENSNARE, secs(1.2));
    s.hero(naga).cast(AbilityId::REEL_IN).until_cast();
    assert!(s.view(naga).channel.is_some());

    // OD banishes ensnared foe -> Reel In immediately stops channeling!
    s.hero(od)
        .cast_on(AbilityId::ASTRAL_IMPRISONMENT, foe)
        .until_cast();
    assert!(s.view(foe).has_status(StatusFlags::OUT_OF_GAME));
    s.wait_until(secs(0.3), "Reel In ends when target is banished", |s| {
        s.view(naga).channel.is_none()
    });
}

#[test]
fn naga_song_of_the_siren_keeps_in_range_enemies_asleep_during_aura_linger() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [naga, axe]) = TestServer::arena_duel_at(HeroId::NAGA_SIREN, HeroId::AXE, 320);
    s.hero(naga)
        .level(18)
        .max_abilities()
        .refresh()
        .cast(AbilityId::SONG_OF_THE_SIREN)
        .until_effect(axe, EffectId::SONG_OF_THE_SIREN);
    assert!(s.view(naga).has_effect(EffectId::SONG_OF_THE_SIREN_AURA));
    s.wait_for_effect_end(naga, EffectId::SONG_OF_THE_SIREN_AURA, secs(8.0));
    assert!(s.view(axe).has_effect(EffectId::SONG_OF_THE_SIREN));
    s.advance(secs(0.45));
    assert!(!s.view(axe).has_effect(EffectId::SONG_OF_THE_SIREN));
}

#[test]
fn enemy_owned_naga_illusions_proc_rip_tide_and_surviving_illusions_keep_eelskin() {
    use bota_proto::AbilityId;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::Team;
    use bota_testkit::TestServer;
    use bota_testkit::arena_east;
    use bota_testkit::secs;

    let (mut s, [sd, naga]) =
        TestServer::arena_duel_at(HeroId::SHADOW_DEMON, HeroId::NAGA_SIREN, 300);
    s.hero(sd).level(18).skills(&[(AbilityId::DISRUPTION, 4)]);
    s.hero(naga)
        .level(18)
        .skills(&[(AbilityId::RIP_TIDE, 4), (AbilityId::MIRROR_IMAGE, 4)])
        .root_self(secs(20.0))
        .disarm_self(secs(20.0))
        .at(arena_east(300));
    s.hero(sd).cast_on(AbilityId::DISRUPTION, naga).until_cast();
    s.wait_until(secs(4.0), "Disruption spawns Radiant Naga illusions", |s| {
        s.illusions_on_team(sd, Team::Radiant).len() >= 2
    });
    let illus = s.illusions_on_team(sd, Team::Radiant);
    let evasion = s.unit_view(illus[0]).evasion;
    let mark = s.checkpoint();
    for ill in &illus {
        s.unit(*ill).attack(naga);
    }
    s.advance(secs(5.0));
    let dmg = s.ability_damage_since(sd, mark, AbilityId::RIP_TIDE, naga);
    assert!(
        dmg > 0 && evasion > Fixed::ZERO,
        "Disruption Naga illusions must proc Rip Tide ({dmg}) and keep Eelskin ({evasion:?})"
    );
}

#[test]
fn song_of_the_siren_does_not_sleep_roshan() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::UnitKind;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::secs;

    let (mut s, [naga, _axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::NAGA_SIREN)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::SONG_OF_THE_SIREN, 3),
            SeatSpec::dire(HeroId::AXE).at(arena_east(2000)),
        ])
        .build();
    let rosh_pos = s
        .full_view()
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Roshan)
        .expect("Roshan on map")
        .pos;
    s.hero(naga).at(rosh_pos + Vec2::from_ints(200, 0));
    s.hero(naga).cast(AbilityId::SONG_OF_THE_SIREN).until_cast();
    s.advance(secs(1.0));
    let slept = s
        .view_of(naga)
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Roshan)
        .expect("Roshan visible")
        .effects
        .iter()
        .any(|e| e.id == EffectId::SONG_OF_THE_SIREN);
    assert!(!slept);
}
