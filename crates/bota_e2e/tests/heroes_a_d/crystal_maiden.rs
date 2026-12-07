//! End-to-end causal tests for Crystal Maiden.

use bota_core::Talent;
use bota_proto::{
    AbilityId as Ab, ControlKind, CreepTier, EffectId as Ef, Fixed, HeroId, Inflictor, ItemId,
    StatusFlags, Team, UnitKind,
};
use bota_testkit::{
    ARENA_WEST, SeatHandle, SeatSpec, TestServer, UnitHandle, dist_units, east, ms, offset, secs,
};

fn find_crystal_clone(s: &TestServer, cm: SeatHandle) -> Option<UnitHandle> {
    let cm_id = s.view(cm).id;
    s.find_units(cm, |u| u.id != cm_id && u.max_hp == 150 && u.hp > 0)
        .into_iter()
        .next()
}

#[test]
fn crystal_maiden_l10_stat_talents() {
    let (mut s, [cm, _]) = TestServer::arena_duel_at(HeroId::CRYSTAL_MAIDEN, HeroId::PUDGE, 400);
    s.hero(cm).level(10);
    let int0 = s.view(cm).attributes.intelligence.to_int();
    s.hero(cm).talent(Talent::Intelligence12);
    assert_eq!(s.view(cm).attributes.intelligence.to_int(), int0 + 12);

    // Level 27 unlocks the opposite L10 branch as well.
    s.hero(cm).level(27);
    let hp0 = s.view(cm).max_hp;
    s.hero(cm).talent(Talent::Hp200);
    assert_eq!(s.view(cm).max_hp, hp0 + 200);
}

#[test]
fn crystal_nova_damage_slow_flying_vision_dispel_and_talents() {
    let (mut s, [cm, foe]) = TestServer::arena_duel_at(HeroId::CRYSTAL_MAIDEN, HeroId::PUDGE, 500);
    s.all_vision(false);
    s.hero(cm).level(15).learn(Ab::CRYSTAL_NOVA, 4).hold();
    s.hero(foe).hold();

    let foe_pos = s.view(foe).pos;
    let (ms0, as0) = (s.view(foe).move_speed, s.view(foe).attack_speed);
    let m1 = s.checkpoint();
    s.hero(cm).cast_on(Ab::CRYSTAL_NOVA, foe_pos).until_cast();
    assert_eq!(
        s.events_for(cm)
            .since(m1)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::CRYSTAL_NOVA))
            .amounts(),
        [190]
    );
    assert!(s.view(foe).has_effect(Ef::CRYSTAL_NOVA));
    assert!(s.view(foe).move_speed < ms0);
    assert_eq!(s.view(foe).attack_speed, as0 - 75);

    // Flying vision: Radiant still sees foe even when CM moves 2500u away!
    s.hero(cm).at(east(ARENA_WEST, -2500)).hold();
    s.advance(ms(100));
    assert!(
        s.view_of(cm).seat_hero(foe).is_some(),
        "Crystal Nova grants flying vision"
    );
    s.hero(cm).at(ARENA_WEST).hold();

    // Basic dispel removes Crystal Nova slow.
    s.hero(foe)
        .item(ItemId::LOTUS_ORB)
        .use_item_on(ItemId::LOTUS_ORB, foe);
    s.wait_for_effect_end(foe, Ef::CRYSTAL_NOVA, secs(1.0));

    // L15L (-4.5s CD: 8s -> 3.5s) & L25L (+300 dmg: 260 -> 560 -> 409 after 27% MR).
    s.hero(cm)
        .level(25)
        .talent(Talent::CrystalNovaCooldown)
        .talent(Talent::CrystalNovaDamage)
        .refresh_hero(true, true);
    let m2 = s.checkpoint();
    s.hero(cm).cast_on(Ab::CRYSTAL_NOVA, foe_pos).until_cast();
    let cd = s.ticks_to_dur(s.view(cm).ability(Ab::CRYSTAL_NOVA).cooldown_left);
    assert!(
        (cd.as_secs_f64() - 3.5).abs() < 0.15,
        "L15L CD 3.5s, got {cd:?}"
    );
    assert_eq!(
        s.events_for(cm)
            .since(m2)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::CRYSTAL_NOVA))
            .amounts(),
        [409]
    );
}

#[test]
fn frostbite_root_disarm_true_sight_dot_creep_4x_and_talents() {
    let (mut s, [cm, foe]) = TestServer::arena_duel_at(HeroId::CRYSTAL_MAIDEN, HeroId::PUDGE, 400);
    s.hero(cm)
        .level(15)
        .learn(Ab::FROSTBITE, 4)
        .control(cm, ControlKind::Disarm, secs(30.0))
        .hold();
    s.hero(foe).item(ItemId::SHADOW_BLADE).hold();

    // Invisible foe is revealed by Frostbite's True Sight!
    s.all_vision(false);
    let m1 = s.checkpoint();
    s.hero(cm).cast_on(Ab::FROSTBITE, foe).until_cast();
    assert!(s.view(foe).has_effect(Ef::FROSTBITE));
    assert!(s.view(foe).is_rooted());
    assert!(s.view(foe).is_disarmed());
    s.hero(foe).use_item(ItemId::SHADOW_BLADE);
    s.advance(secs(0.6));
    assert!(
        s.view_of(cm).seat_hero(foe).is_some(),
        "Frostbite provides True Sight"
    );
    s.all_vision(true);

    // Full 3.0s duration: 12 beats of 19 damage (25 * 0.73 = 18.25 -> 19).
    s.wait_for_effect_end(foe, Ef::FROSTBITE, secs(3.5));
    assert_eq!(
        s.events_for(cm)
            .since(m1)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::FROSTBITE))
            .amounts(),
        [19; 12]
    );

    // Basic lane creep takes 4x damage (100 per 0.25s beat).
    let creep = s.spawn_demo_lane_creep(
        cm,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        east(ARENA_WEST, 300),
    );
    s.unit(creep).hold();
    let mc = s.checkpoint();
    s.hero(cm)
        .refresh_hero(true, true)
        .cast_on(Ab::FROSTBITE, creep)
        .until_cast();
    s.advance(secs(0.35));
    assert_eq!(
        s.events_for(cm)
            .since(mc)
            .damaged_unit(creep.id())
            .by(Inflictor::Ability(Ab::FROSTBITE))
            .amounts()[0],
        100
    );

    // Linken's Sphere blocks Frostbite.
    s.hero(foe).item(ItemId::LINKENS_SPHERE);
    s.hero(cm)
        .refresh_hero(true, true)
        .cast_on(Ab::FROSTBITE, foe)
        .until_cast();
    assert!(!s.view(foe).has_effect(Ef::FROSTBITE));

    // L15R (+100 cast range: 600 -> 700, verified causally from 650u) & L25R (+1.0s duration: 3s -> 4s).
    s.hero(cm)
        .at(ARENA_WEST)
        .level(25)
        .refresh_hero(true, true)
        .hold();
    s.hero(foe).at(east(ARENA_WEST, 650)).hold();
    s.hero(cm).cast_on(Ab::FROSTBITE, foe).until_cast();
    assert!(
        s.view(cm).pos.x > ARENA_WEST.x,
        "without L15R talent, CM walks closer from 650u"
    );
    s.wait_for_effect_end(foe, Ef::FROSTBITE, secs(3.5));
    s.hero(foe).at(east(ARENA_WEST, 1500)).hold();
    s.hero(cm)
        .stop()
        .at(ARENA_WEST)
        .hold()
        .talent(Talent::FrostbiteCastRange)
        .talent(Talent::FrostbiteDuration)
        .refresh_hero(true, true)
        .hold();
    s.hero(foe).at(east(ARENA_WEST, 650)).hold();
    s.hero(cm).cast_on(Ab::FROSTBITE, foe).until_cast();
    assert_eq!(
        s.view(cm).pos,
        ARENA_WEST,
        "with L15R +100 range (700u), CM casts from 650u without moving"
    );
    let dur = s.ticks_to_dur(
        s.view(foe)
            .effect(Ef::FROSTBITE)
            .unwrap()
            .ticks_total
            .unwrap(),
    );
    assert!(
        (dur.as_secs_f64() - 4.0).abs() < 0.15,
        "L25R Frostbite 4.0s, got {dur:?}"
    );
}

#[test]
fn arcane_aura_global_proximity_self_amp_death_and_break() {
    let (mut s, [cm, _foe, near_ally, far_ally]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::CRYSTAL_MAIDEN).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(east(ARENA_WEST, 400)),
            SeatSpec::radiant(HeroId::SVEN).at(east(ARENA_WEST, 400)),
            SeatSpec::radiant(HeroId::SVEN).at(east(ARENA_WEST, 3000)),
        ])
        .build();
    s.hero(cm).level(7).hold();
    s.hero(near_ally).hold();
    s.hero(far_ally).hold();
    s.advance(ms(100));
    let (near0, far0, cm0) = (
        s.view(near_ally).mana_regen,
        s.view(far_ally).mana_regen,
        s.view(cm).mana_regen,
    );

    s.hero(cm).learn(Ab::BRILLIANCE_AURA, 4);
    s.advance(ms(150));
    assert!(s.view(near_ally).has_effect(Ef::BRILLIANCE_AURA_EFFECT));
    assert!(s.view(far_ally).has_effect(Ef::BRILLIANCE_AURA_EFFECT));
    let near_gain = s.view(near_ally).mana_regen - near0;
    let far_gain = s.view(far_ally).mana_regen - far0;
    assert!(near_gain > far_gain * Fixed::from_int(2));
    assert!(s.view(cm).mana_regen > cm0 + near_gain);

    // Break disables aura & self mana regen amp.
    s.apply_silver_edge_break(cm);
    s.advance(ms(150));
    assert_eq!(s.view(far_ally).mana_regen, far0);
    assert_eq!(s.view(cm).mana_regen, cm0);
    s.wait_for_status_end(cm, StatusFlags::BROKEN, secs(5.5));
    s.advance(ms(200));
    assert!(s.view(near_ally).has_effect(Ef::BRILLIANCE_AURA_EFFECT));

    // Killing CM lets Arcane Aura expire after linger.
    s.hero(cm).suicide();
    s.wait_for_death(cm, secs(1.0));
    s.wait_for_effect_end(near_ally, Ef::BRILLIANCE_AURA_EFFECT, secs(1.5));
    assert_eq!(s.view(near_ally).mana_regen, near0);

    // Non-CM match has no Arcane Aura.
    let (mut s2, [sven, _]) = TestServer::arena_duel_at(HeroId::SVEN, HeroId::PUDGE, 400);
    s2.advance(ms(200));
    assert!(!s2.view(sven).has_effect(Ef::BRILLIANCE_AURA_EFFECT));
}

#[test]
fn glacial_guard_innate_barrier_scaling_soak_dispel_break_and_l20_talent() {
    let (mut s, [cm, oracle]) =
        TestServer::arena_duel_at(HeroId::CRYSTAL_MAIDEN, HeroId::ORACLE, 400);
    s.hero(cm).level(10).learn(Ab::CRYSTAL_NOVA, 4).hold();
    s.hero(oracle).level(7).learn(Ab::FORTUNES_END, 4).hold();

    // L10 without talent: 50% of 175 mana = 87 physical barrier.
    let __v1 = s.view(oracle).pos;
    s.hero(cm).cast_on(Ab::CRYSTAL_NOVA, __v1).until_cast();
    assert_eq!(s.view(cm).barrier_remaining(Ef::CRYSTAL_NOVA_BARRIER), 87);

    // Soaks physical auto-attack from enemy without losing HP.
    let hp0 = s.view(cm).hp;
    let m = s.checkpoint();
    s.hero(oracle).attack(cm);
    s.wait_until(
        secs(2.0),
        "Oracle physical attack absorbed by barrier",
        |s| s.view(cm).barrier_remaining(Ef::CRYSTAL_NOVA_BARRIER) < 87,
    );
    s.hero(oracle).hold();
    assert_eq!(s.view(cm).hp, hp0);
    let _ = m;

    // Basic dispel (Fortune's End — stop channel immediately so projectile launches) removes Glacial Guard barrier.
    s.hero(oracle).cast_on(Ab::FORTUNES_END, cm).until_cast();
    s.hero(oracle).stop();
    s.wait_until(secs(1.5), "Fortune's End dispels barrier", |s| {
        s.view(cm).barrier_remaining(Ef::CRYSTAL_NOVA_BARRIER) == 0
    });

    // L20R (+20% -> 70% at L20: 30 + 2*20 + 20 = 90%; or check > base 70% at L20!).
    s.hero(cm).level(20).refresh_hero(true, true);
    let __v1 = s.view(oracle).pos;
    s.hero(cm).cast_on(Ab::CRYSTAL_NOVA, __v1).until_cast();
    let bar_l20 = s.view(cm).barrier_remaining(Ef::CRYSTAL_NOVA_BARRIER);
    s.hero(oracle)
        .refresh_hero(true, true)
        .cast_on(Ab::FORTUNES_END, cm)
        .until_cast();
    s.hero(oracle).stop();
    s.wait_until(secs(1.5), "dispels", |s| {
        s.view(cm).barrier_remaining(Ef::CRYSTAL_NOVA_BARRIER) == 0
    });
    let __v1 = s.view(oracle).pos;
    s.hero(cm)
        .talent(Talent::GlacialGuardManaMultiplier)
        .refresh_hero(true, true)
        .cast_on(Ab::CRYSTAL_NOVA, __v1)
        .until_cast();
    assert_eq!(
        s.view(cm).barrier_remaining(Ef::CRYSTAL_NOVA_BARRIER),
        bar_l20 + 175 * 20 / 100
    );

    // Break suppresses Glacial Guard.
    s.hero(oracle)
        .refresh_hero(true, true)
        .cast_on(Ab::FORTUNES_END, cm)
        .until_cast();
    s.hero(oracle).stop();
    s.wait_until(secs(1.5), "dispels", |s| {
        s.view(cm).barrier_remaining(Ef::CRYSTAL_NOVA_BARRIER) == 0
    });
    s.apply_silver_edge_break(cm);
    let __v1 = s.view(oracle).pos;
    s.hero(cm)
        .refresh_hero(true, true)
        .cast_on(Ab::CRYSTAL_NOVA, __v1)
        .until_cast();
    assert_eq!(s.view(cm).barrier_remaining(Ef::CRYSTAL_NOVA_BARRIER), 0);
}

#[test]
fn freezing_field_channel_slow_explosions_scepter_mobile_frostbite_and_stop_bar() {
    let (mut s, [cm, foe]) = TestServer::arena_duel_at(HeroId::CRYSTAL_MAIDEN, HeroId::PUDGE, 300);
    s.hero(cm)
        .level(20)
        .learn(Ab::FROSTBITE, 4)
        .learn(Ab::FREEZING_FIELD, 3)
        .talent(Talent::FreezingFieldDamage)
        .hold();
    s.hero(foe).level(25).item(ItemId::HEART).hold();

    // Non-Scepter stationary channel slows & damages enemy, cancelled by Move/Stop.
    let m1 = s.checkpoint();
    s.hero(cm).cast(Ab::FREEZING_FIELD).until_cast();
    s.advance(secs(1.5));
    assert!(s.view(cm).is_channeling());
    assert!(s.view(foe).has_effect(Ef::FREEZING_FIELD_SLOW));
    s.hero(cm).stop();
    s.advance(ms(100));
    assert!(!s.view(cm).is_channeling());

    s.hero(cm)
        .refresh_hero(true, true)
        .cast(Ab::FREEZING_FIELD)
        .until_cast();
    s.wait_until(secs(4.0), "Freezing Field explosions damage foe", |s| {
        s.events_for(cm)
            .since(m1)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::FREEZING_FIELD))
            .total()
            > 0
    });
    s.hero(cm).stop();

    // Scepter: mobile (-75% MS), swaps FREEZING_FIELD_STOP onto bar, applies Frostbite after 2.0s,
    // interrupted by stun, and FREEZING_FIELD_STOP cancels cleanly!
    s.hero(cm).scepter().refresh_hero(true, true);
    assert!(s.view(cm).try_ability(Ab::FREEZING_FIELD_STOP).is_none());
    assert!(s.view(cm).ability(Ab::FREEZING_FIELD).visible);
    let (cm_start, ms0) = (s.view(cm).pos, s.view(cm).move_speed);

    s.hero(cm).cast(Ab::FREEZING_FIELD).until_cast();
    assert!(s.view(cm).move_speed < ms0);
    assert!(s.view(cm).ability(Ab::FREEZING_FIELD_STOP).visible);
    assert!(!s.view(cm).ability(Ab::FREEZING_FIELD).visible);

    s.hero(cm).move_to(offset(cm_start, 0, 300));
    s.advance(secs(1.6));
    assert!(
        !s.view(foe).has_effect(Ef::FROSTBITE),
        "not Frostbitten before 2.0s"
    );
    s.wait_for_effect(foe, Ef::FROSTBITE, secs(1.2));
    assert_ne!(
        s.view(cm).pos,
        cm_start,
        "moved during Scepter Freezing Field"
    );

    // Cancel via FREEZING_FIELD_STOP -> bar restores FREEZING_FIELD.
    s.hero(cm).cast(Ab::FREEZING_FIELD_STOP).until_cast();
    assert!(s.view(cm).try_ability(Ab::FREEZING_FIELD_STOP).is_none());
    assert!(s.view(cm).ability(Ab::FREEZING_FIELD).visible);

    // Enemy stun interrupts Scepter Freezing Field.
    s.hero(cm)
        .refresh_hero(true, true)
        .cast(Ab::FREEZING_FIELD)
        .until_cast();
    assert!(s.view(cm).ability(Ab::FREEZING_FIELD_STOP).visible);
    s.hero(foe).stun(cm, secs(1.0));
    s.advance(ms(150));
    assert!(s.view(cm).try_ability(Ab::FREEZING_FIELD_STOP).is_none());
}

#[test]
fn crystal_clone_slide_during_channel_shatter_expiry_and_item_refusals() {
    let (mut s, [cm, foe]) = TestServer::arena_duel_at(HeroId::CRYSTAL_MAIDEN, HeroId::PUDGE, 250);
    s.hero(cm)
        .level(12)
        .learn(Ab::CRYSTAL_NOVA, 4)
        .learn(Ab::FROSTBITE, 4)
        .learn(Ab::FREEZING_FIELD, 2)
        .shard()
        .hold();
    s.hero(foe)
        .item(ItemId::HAND_OF_MIDAS)
        .item(ItemId::HELM_OF_THE_DOMINATOR)
        .item(ItemId::HELM_OF_THE_OVERLORD)
        .control(foe, ControlKind::Disarm, secs(30.0))
        .hold();

    // Cast Crystal Clone DURING Freezing Field channel -> slides 275u WITHOUT breaking channel!
    let start = s.view(cm).pos;
    s.hero(cm).cast(Ab::FREEZING_FIELD).until_cast();
    assert!(s.view(cm).is_channeling());
    s.hero(cm)
        .cast_on(Ab::CRYSTAL_CLONE, offset(start, 0, 500))
        .until_cast();
    s.advance(secs(0.5));
    assert!(
        s.view(cm).is_channeling(),
        "Crystal Clone preserves Freezing Field channel"
    );
    assert!((dist_units(s.view(cm).pos, start) - 275).abs() <= 15);
    s.hero(cm).stop();

    // Ensure a fresh 150 HP statue (Freezing Field's random explosions can shatter CM's own clone).
    let clone = match find_crystal_clone(&s, cm) {
        Some(c) => c,
        None => {
            s.wait_for_effect_end(foe, Ef::FROSTBITE, secs(3.5));
            s.hero(cm)
                .at(ARENA_WEST)
                .hold()
                .refresh_hero(true, true)
                .cast_on(Ab::CRYSTAL_CLONE, offset(ARENA_WEST, 0, 500))
                .until_cast();
            find_crystal_clone(&s, cm).expect("150 HP Crystal Clone statue")
        }
    };
    assert_eq!(s.unit_view(clone).max_hp, 150);

    // Statue rejects Midas, Dominator, and Overlord!
    let clone_pos = s.unit_view(clone).pos;
    let foe_clone_id = s
        .view_of(foe)
        .units()
        .find(|u| u.team == Team::Radiant && dist_units(u.pos, clone_pos) <= 10)
        .expect("foe sees Crystal Clone statue")
        .id;
    let foe_g0 = s.player(foe).gold();
    s.hero(foe).use_item_on(ItemId::HAND_OF_MIDAS, foe_clone_id);
    s.advance(secs(0.3));
    s.hero(foe)
        .use_item_on(ItemId::HELM_OF_THE_DOMINATOR, foe_clone_id);
    s.advance(secs(0.3));
    s.hero(foe)
        .use_item_on(ItemId::HELM_OF_THE_OVERLORD, foe_clone_id);
    s.advance(secs(0.3));
    assert!(s.try_unit_view(clone).is_some());
    assert_eq!(s.unit_view(clone).team, Team::Radiant);
    assert_eq!(s.player(foe).gold(), foe_g0);

    // Shattering own clone with Frostbite or Crystal Nova Frostbites nearby foe!
    s.hero(cm).stop();
    s.hero(cm).cast_on(Ab::FROSTBITE, clone).until_cast();
    s.wait_until(secs(1.5), "own Frostbite shatters clone", |s| {
        s.try_unit_view(clone).is_none()
    });
    assert!(s.view(foe).has_effect(Ef::FROSTBITE));

    // Natural 5s expiry shatters clone and Frostbites nearby enemy.
    s.wait_for_effect_end(foe, Ef::FROSTBITE, secs(3.5));
    let __v1 = s.view(cm).pos;
    s.hero(cm)
        .refresh_hero(true, true)
        .cast_on(Ab::CRYSTAL_CLONE, offset(__v1, 0, 500))
        .until_cast();
    let clone2 = find_crystal_clone(&s, cm).expect("2nd clone");
    let __v1 = s.unit_view(clone2).pos;
    s.hero(foe).at(east(__v1, 200)).hold();
    s.wait_until(
        secs(5.5),
        "clone expires naturally and Frostbites foe",
        |s| s.try_unit_view(clone2).is_none() && s.view(foe).has_effect(Ef::FROSTBITE),
    );
}

#[test]
fn drafted_scepter_freezing_field_requires_learned_frostbite_and_edda_nova() {
    for (first, rank) in [(Ab::WARCRY, 0), (Ab::FROSTBITE, 0), (Ab::FROSTBITE, 4)] {
        let (mut s, [sven, foe]) = TestServer::builder()
            .arena_defaults()
            .ability_draft(vec![
                bota_proto::DraftedKit::new(
                    bota_proto::SlotId(0),
                    vec![
                        first,
                        Ab::CRYSTAL_NOVA,
                        Ab::BRILLIANCE_AURA,
                        Ab::FREEZING_FIELD,
                    ],
                ),
                bota_proto::DraftedKit::new(
                    bota_proto::SlotId(1),
                    vec![Ab::MEAT_HOOK, Ab::ROT, Ab::MEAT_SHIELD, Ab::DISMEMBER],
                ),
            ])
            .seats([
                SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST),
                SeatSpec::dire(HeroId::PUDGE).at(east(ARENA_WEST, 350)),
            ])
            .build();
        s.hero(sven)
            .level(18)
            .learn(Ab::FREEZING_FIELD, 1)
            .scepter()
            .hold();
        if rank > 0 {
            s.hero(sven).learn(Ab::FROSTBITE, rank);
        }
        s.hero(foe).level(25).item(ItemId::HEART).hold();
        s.hero(sven).cast(Ab::FREEZING_FIELD).until_cast();
        s.advance(secs(2.4));
        assert!(s.view(foe).has_effect(Ef::FREEZING_FIELD_SLOW));
        assert_eq!(s.view(foe).has_effect(Ef::FROSTBITE), rank > 0);
    }

    // Eldwurm's Edda lifts Crystal Nova to rank 5 and casts cleanly.
    let (mut s, [cm, foe]) = TestServer::arena_duel_at(HeroId::CRYSTAL_MAIDEN, HeroId::PUDGE, 500);
    s.hero(cm)
        .level(15)
        .learn(Ab::CRYSTAL_NOVA, 4)
        .item("item_eldwurms_edda")
        .consume_edda(Ab::CRYSTAL_NOVA);
    let __v1 = s.view(foe).pos;
    s.hero(cm).cast_on(Ab::CRYSTAL_NOVA, __v1).until_cast();
    assert!(s.view(foe).has_effect(Ef::CRYSTAL_NOVA));
}

#[test]
fn crystal_clone_does_not_apply_unlearned_frostbite_when_enemy_destroys_it() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::TestServer;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [cm, lina]) = TestServer::arena_duel_at(HeroId::CRYSTAL_MAIDEN, HeroId::LINA, 350);
    s.hero(cm).shard().at(ARENA_WEST).stop();
    assert_eq!(s.view(cm).ability(AbilityId::FROSTBITE).level, Some(0));
    s.hero(lina)
        .item(ItemId::DAGON_2)
        .at(arena_east(250))
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    s.hero(cm)
        .cast_on(
            AbilityId::CRYSTAL_CLONE,
            ARENA_WEST - Vec2::from_ints(240, 0),
        )
        .until_cast();
    s.advance(ms(500));
    let clone_id = s
        .view_of(lina)
        .units
        .iter()
        .find(|u| {
            u.effects
                .iter()
                .any(|e| e.id == EffectId::CRYSTAL_CLONE_STATUE)
        })
        .expect("enemy sees Crystal Clone")
        .id;
    s.hero(lina)
        .use_item_on(ItemId::DAGON_2, clone_id)
        .until_cast();
    s.advance(ms(350));
    assert!(s.view_of(lina).unit(clone_id).is_none_or(|u| u.hp == 0));
    assert!(!s.view(lina).has_effect(EffectId::FROSTBITE));
}

#[test]
fn crystal_maiden_glacial_guard_barriers_keep_independent_eight_second_durations() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_testkit::ARENA_EAST;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatHandle;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;
    fn barrier_for_effect(s: &TestServer, seat: SeatHandle, effect: EffectId) -> u32 {
        s.view(seat)
            .barriers
            .iter()
            .filter(|b| b.effect == Some(effect))
            .map(|b| b.remaining)
            .sum()
    }

    let (mut s, [cm, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::CRYSTAL_MAIDEN)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities(),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
        ])
        .build();
    s.hold_and_disarm_all(&[cm, axe], secs(20.0));

    s.hero(cm).cast_on(AbilityId::FROSTBITE, axe).until_cast();
    s.advance(secs(0.5));
    let first_barrier = barrier_for_effect(&s, cm, EffectId::CRYSTAL_NOVA_BARRIER);
    assert!(first_barrier > 0);

    // Wait 5.0s then cast Crystal Nova to stack a second independent 8.0s barrier.
    s.advance(secs(5.0));
    let axe_pos = s.view(axe).pos;
    s.hero(cm)
        .cast_on(AbilityId::CRYSTAL_NOVA, axe_pos)
        .until_cast();
    s.advance(secs(0.5));
    let combined = barrier_for_effect(&s, cm, EffectId::CRYSTAL_NOVA_BARRIER);
    let second_barrier = combined.saturating_sub(first_barrier);
    assert!(second_barrier > 0);

    // Advance 3.5s: first barrier (~9s old > 8s) expires while second (~4s < 8s) persists.
    s.advance(secs(3.5));
    assert_eq!(
        barrier_for_effect(&s, cm, EffectId::CRYSTAL_NOVA_BARRIER),
        second_barrier
    );
}

/// M4 + M8 / heroes-01 H01-114: Crystal Maiden's Arcane Aura must grant mana regen to allied lane creeps.
#[test]
fn crystal_maiden_arcane_aura_grants_mana_regen_to_allied_lane_creeps() {
    use bota_proto::AbilityId;
    use bota_proto::CreepTier;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::Team;
    use bota_proto::UnitKind;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::arena_east;
    use bota_testkit::assert_fixed_near;
    use bota_testkit::secs;

    let (mut s, [cm, _axe]) = TestServer::arena([
        Seat::rad(HeroId::CRYSTAL_MAIDEN),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .build();

    let ranged = s.spawn_demo_lane_creep(
        cm,
        Team::Radiant,
        UnitKind::CreepRanged,
        CreepTier::Normal,
        arena_east(-100),
    );
    let mreg_before = s.unit_view(ranged).mana_regen;
    s.hero(cm).level(11).max_abilities();
    s.wait_until(
        secs(2.0),
        "Arcane Aura updates allied creep mana regen",
        |s| s.unit_view(ranged).mana_regen > mreg_before,
    );
    // proximity_mana_regen_tooltip per level (the creep stands within the 1200 proximity radius).
    let close_mana_regen = [
        Fixed::from_ratio(12, 10),
        Fixed::from_ratio(18, 10),
        Fixed::from_ratio(24, 10),
        Fixed::from_ratio(30, 10),
    ];
    let level = s
        .view(cm)
        .ability_level(AbilityId::BRILLIANCE_AURA)
        .expect("Arcane Aura level");
    assert_fixed_near(
        s.unit_view(ranged).mana_regen - mreg_before,
        close_mana_regen[usize::from(level) - 1],
        Fixed::from_ratio(1, 1000),
        "Dota 7.42a: Crystal Maiden Arcane Aura must give allied lane creeps its close mana regen",
    );
}

/// Local / heroes-01 H01-113: Crystal Maiden Scepter Freezing Field must apply Frostbite to each
/// enemy hero at most ONCE per cast, NOT repeatedly every 1.75s.
#[test]
fn crystal_maiden_scepter_freezing_field_frostbites_enemy_only_once() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::ms;
    use bota_testkit::secs;
    use std::cell::Cell;
    use std::time::Duration;

    let (mut s, [cm, axe]) = TestServer::arena([
        Seat::rad(HeroId::CRYSTAL_MAIDEN)
            .level(18)
            .max_abilities()
            .scepter(),
        Seat::dire(HeroId::AXE)
            .east(250)
            .level(18)
            .max_abilities()
            .items([ItemId::HEART; 3]),
    ])
    .build();

    s.hero(cm).invulnerable(true);
    s.hero(cm).cast(AbilityId::FREEZING_FIELD).until_cast();
    let applications = Cell::new(0u32);
    let prev_rem: Cell<Option<Duration>> = Cell::new(None);
    let stop_at = s.game_time() + secs(6.0);
    // Keep Axe topped up over the 6s Freezing Field window and count distinct Frostbite applications.
    let mut next_heal = s.game_time() + secs(1.0);
    while s.game_time() < stop_at {
        let seg_end = next_heal.min(stop_at);
        let _ = s.observe_until(
            "observe Frostbite applications during Scepter Freezing Field",
            |s| {
                match s.view(axe).effect_remaining(EffectId::FROSTBITE) {
                    Some(rem) => {
                        let prev = prev_rem.get();
                        if prev.is_none_or(|p| rem > p + ms(300)) {
                            applications.set(applications.get() + 1);
                        }
                        prev_rem.set(Some(rem));
                    }
                    None => prev_rem.set(None),
                }
                false
            },
            |s| s.game_time() >= seg_end,
        );
        s.hero(axe).set_pools(100, 100);
        next_heal += secs(1.0);
    }
    assert_eq!(
        applications.get(),
        1,
        "Dota 7.42a: Scepter Freezing Field applies Frostbite ONCE per cast to a given enemy, NOT repeatedly every 1.75s"
    );
}
