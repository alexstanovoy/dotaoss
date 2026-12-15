//! Sand King (`npc_dota_hero_sand_king`) Dota 7.42 behavioral E2E tests.

use dotaoss_core::NeutralKind;
use dotaoss_proto::{AbilityId as Ab, DamageKind, EffectId as Ef, HeroId, ItemId};
use dotaoss_testkit::{DurationExt, Seat, TestServer, arena_east};

use dotaoss_scenarios::helpers::{HOME, arena, assert_dmg_by, fx, home_dx, passive_arena, pt};

fn sk() -> Seat {
    Seat::rad(HeroId::SAND_KING).at(HOME)
}

fn pudge(dx: i32) -> Seat {
    Seat::dire(HeroId::PUDGE).at(home_dx(dx))
}

#[test]
fn sand_king_l1_stats_and_innate_match_742() {
    let (s, [sk, _]) = arena([sk(), pudge(600)]);
    let v = s.view(sk);
    assert_eq!(
        (
            v.attributes.strength,
            v.attributes.agility,
            v.attributes.intelligence,
            v.max_hp,
            v.max_mana,
            v.move_speed,
            v.attack_range,
        ),
        (fx(23), fx(19), fx(17), 660, 279, fx(290), fx(150))
    );
}

#[test]
fn burrowstrike_line_stun_linkens_bypass_and_scepter_range() {
    let (mut s, [sk, foe]) = passive_arena([
        sk().level(7).learn(Ab::BURROWSTRIKE, 4),
        pudge(500).level(15).item(ItemId::LINKENS_SPHERE),
    ]);
    let mid_creep = s.spawn_demo_neutral_at(sk, NeutralKind::CentaurKhan, home_dx(250));
    s.hero(sk).stun(mid_creep, 5.s());

    let (foe_pos, foe_hp0) = (s.view(foe).pos, s.view(foe).hp);
    let creep_dmg = s
        .measure(sk, |s| {
            s.hero(sk).cast_on(Ab::BURROWSTRIKE, foe_pos).until_cast();
            // Dota 7.42a build 6997 deals the damage
            // at the end of the 0.52 s knock-up, after the line reaches the victim.
            s.wait_for_damage_on(sk, foe, 1.s());
        })
        .damaged_unit(mid_creep.id())
        .by(Ab::BURROWSTRIKE)
        .total();
    assert!(s.view(sk).pos.within(foe_pos, fx(64)));
    assert_eq!(creep_dmg, 290);
    assert!(s.view(foe).hp < foe_hp0 - 150);
    s.expect_effect(foe, Ef::BURROWSTRIKE_STUN);
    s.expect_effect(foe, Ef::CAUSTIC_FINALE_ORB);
    assert!(s.view(foe).item_ready(ItemId::LINKENS_SPHERE));

    // Scepter increases Burrowstrike cast range 775 -> 1200.
    s.hero(sk).scepter().at(HOME).refresh_hero(true, true);
    s.advance(50.ms());
    let far = home_dx(1150);
    s.hero(sk).cast_on(Ab::BURROWSTRIKE, far).until_cast();
    s.advance(200.ms());
    assert!(s.view(sk).pos.within(far, fx(80)));
}

#[test]
fn burrowstrike_scepter_delayed_stinger_trail_without_sand_storm() {
    let (mut s, [sk, _]) = arena([
        sk().level(3)
            .skills(&[(Ab::BURROWSTRIKE, 1), (Ab::SCORPION_STRIKE, 1)])
            .scepter()
            .no_auto_attack(),
        pudge(1500),
    ]);
    let from = s.view(sk).pos;
    let inside = s.spawn_demo_neutral_at(sk, NeutralKind::CentaurKhan, from + pt(300, -175));
    let outside = s.spawn_demo_neutral_at(sk, NeutralKind::CentaurKhan, from + pt(300, -225));
    s.hero(sk).stun(inside, 5.s()).stun(outside, 5.s());
    let m = s.checkpoint();
    s.hero(sk)
        .cast_on(Ab::BURROWSTRIKE, from + pt(600, 0))
        .until_cast();
    s.expect_no_effect(sk, Ef::SAND_STORM);
    s.advance(700.ms());
    s.events_for(sk)
        .since(m)
        .damaged_unit(inside.id())
        .kind(DamageKind::Physical)
        .assert_none();
    s.advance(250.ms());
    s.events_for(sk)
        .since(m)
        .damaged_unit(inside.id())
        .kind(DamageKind::Physical)
        .positive()
        .assert_any();
    assert!(s.unit_view(inside).has_effect(Ef::SCORPION_STRIKE_SLOW));
    s.events_for(sk)
        .since(m)
        .damaged_unit(outside.id())
        .assert_none();
}

#[test]
fn sand_storm_damages_fades_invis_l25_slow_phase_break_and_ends_on_leave() {
    let (mut s, [sk, foe]) = passive_arena([
        sk().level(25)
            .skills(&[(Ab::BURROWSTRIKE, 4), (Ab::SAND_STORM, 4)])
            .talent("special_bonus_unique_sand_king_4")
            .item(ItemId::PHASE_BOOTS),
        pudge(250).level(20),
    ]);
    // The victim sees the damage, but only the caster sees the spell behind it while hidden.
    assert_dmg_by(&mut s, sk, foe, Ab::SAND_STORM, |s| {
        s.hero(sk)
            .cast(Ab::SAND_STORM)
            .until_effect(sk, Ef::SAND_STORM);
        // Dota 7.42a build 6997: Sand Storm conceals immediately.
        // Only a subsequent reveal starts the fade delay.
        assert!(s.view(sk).is_invisible());
        s.wait_for_damage_on(foe, foe, 1.s());
    });
    s.expect_effect(foe, Ef::SAND_STORM_SLOW);

    // Phase Boots breaks invisibility, then re-fades after 0.7s.
    s.hero(sk).use_item(ItemId::PHASE_BOOTS).until_cast();
    assert!(!s.view(sk).is_invisible());
    s.wait_until(1.2.s(), "Sand Storm re-fades", |s| {
        s.view(sk).is_invisible()
    });

    // Leaving Sand Storm radius ends the storm.
    s.hero(sk).at(home_dx(1200));
    s.advance(100.ms());
    s.expect_no_effect(sk, Ef::SAND_STORM);
}

#[test]
fn scorpion_strike_applies_slow_and_caustic_finale() {
    let (mut s, [sk, foe]) = arena([
        sk().level(10).learn(Ab::SCORPION_STRIKE, 4),
        pudge(150).level(15).no_auto_attack(),
    ]);
    let (foe_pos, hp0) = (s.view(foe).pos, s.view(foe).hp);
    s.hero(sk)
        .cast_on(Ab::SCORPION_STRIKE, foe_pos)
        .until_cast();
    s.advance(400.ms());
    assert!(s.view(foe).hp < hp0 - 100);
    s.expect_effect(foe, Ef::SCORPION_STRIKE_SLOW);
    s.expect_effect(foe, Ef::CAUSTIC_FINALE_ORB);
}

#[test]
fn caustic_finale_explodes_on_creep_death() {
    let (mut s, [sk, foe]) = arena([
        sk().level(10).item(ItemId::DAGON),
        pudge(300).level(15).no_auto_attack(),
    ]);
    let creep = s.spawn_demo_neutral_at(sk, NeutralKind::Kobold, home_dx(120));
    s.hero(sk).stun(creep, 10.s());
    let _ = s.hero(sk).attack(creep);
    s.wait_until(2.s(), "attack applies Caustic Finale orb", |s| {
        s.unit_view(creep).has_effect(Ef::CAUSTIC_FINALE_ORB)
    });
    s.hero(sk).disarm_self(5.s());
    assert_dmg_by(&mut s, foe, foe, Ab::CAUSTIC_FINALE, |s| {
        s.hero(sk).use_item_on(ItemId::DAGON, creep).until_cast();
        s.advance(150.ms());
    });
    assert!(s.try_unit_view(creep).is_none());
}

#[test]
fn epicenter_cast_point_bkb_magical_damage_reset_and_shard_passive_pulse() {
    let (mut s, [sk, foe]) = passive_arena([
        sk().level(18).skills(&[
            (Ab::BURROWSTRIKE, 1),
            (Ab::SAND_STORM, 1),
            (Ab::SCORPION_STRIKE, 1),
            (Ab::EPICENTER, 3),
        ]),
        pudge(300).level(25).item("item_black_king_bar"),
    ]);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.advance(50.ms());
    let (hp0, bkb_ms, bkb_as) = (
        s.view(foe).hp,
        s.view(foe).move_speed,
        s.view(foe).attack_speed,
    );

    let _ = s.hero(sk).cast(Ab::EPICENTER);
    s.advance(1.6.s());
    s.expect_no_effect(sk, Ef::EPICENTER);
    s.wait_effect(sk, Ef::EPICENTER);
    s.advance(0.6.s());
    assert_eq!(
        (s.view(foe).move_speed, s.view(foe).attack_speed),
        (bkb_ms, bkb_as)
    );
    assert!(s.view(foe).hp < hp0);

    // ResetHero cleans active Epicenter; Shard passively pulses every 3.0s.
    s.hero(sk).reset_hero();
    s.advance(100.ms());
    s.expect_no_effect(sk, Ef::EPICENTER);

    s.hero(sk)
        .at(HOME)
        .level(18)
        .learn(Ab::EPICENTER, 3)
        .shard()
        .disarm_self(10.s());
    s.hero(foe).at(home_dx(300)).set_pools(100, 100);
    assert_dmg_by(&mut s, foe, foe, Ab::EPICENTER, |s| s.advance(3.3.s()));
}

#[test]
fn sand_king_burrowstrike_does_not_apply_caustic_finale_to_creeps() {
    let (mut s, [sk, _]) = TestServer::arena([
        Seat::rad(HeroId::SAND_KING).learn(Ab::BURROWSTRIKE, 1),
        Seat::dire(HeroId::AXE).east(1200),
    ])
    .with_spectator()
    .build();
    s.start_game();
    s.set_game_time(35 * 60);
    let (frog, fpos) = s.spawn_camp_neutral(sk, NeutralKind::AncientFrog);
    s.hero(sk).at(fpos + pt(-220, 0)).stop();
    let frog_id = s.unit_view(frog).id;
    s.measure(sk, |s| {
        s.hero(sk)
            .cast_on(Ab::BURROWSTRIKE, fpos + pt(100, 0))
            .until_cast();
        s.advance(650.ms());
    })
    .damaged_unit(frog_id)
    .by(Ab::BURROWSTRIKE)
    .positive()
    .assert_any();
    assert!(!s.unit_view(frog).has_effect(Ef::CAUSTIC_FINALE_ORB));
}

/// S11-09: Burrowstrike ending inside active Sand Storm immediately keeps invisibility.
#[test]
fn sand_king_burrowstrike_ending_inside_sand_storm_keeps_invisibility() {
    let (mut s, [sk, _]) = passive_arena([
        Seat::rad(HeroId::SAND_KING)
            .level(2)
            .skills(&[(Ab::BURROWSTRIKE, 1), (Ab::SAND_STORM, 1)]),
        Seat::dire(HeroId::AXE).east(1600),
    ]);
    s.hero(sk).cast(Ab::SAND_STORM).until_cast();
    s.wait_until(1.2.s(), "Sand Storm fades invis", |s| {
        s.view(sk).has_effect(Ef::SAND_STORM) && s.view(sk).is_invisible()
    });
    let landing = arena_east(180);
    s.hero(sk)
        .face_toward(landing)
        .cast_on(Ab::BURROWSTRIKE, landing)
        .until_cast();
    s.advance(0.35.s());
    assert!(s.view(sk).pos.x.to_int() >= 8150 && s.view(sk).is_invisible());
    s.expect_effect(sk, Ef::SAND_STORM);
}

/// S11-10: Alt-cast Burrowstrike casts immediately past range and clamps to rank-1 550u.
#[test]
fn sand_king_burrowstrike_alt_cast_casts_immediately_without_walking() {
    let (mut s, [sk, _]) = passive_arena([
        Seat::rad(HeroId::SAND_KING).learn(Ab::BURROWSTRIKE, 1),
        Seat::dire(HeroId::AXE).east(1600),
    ]);
    s.hero(sk).toggle_auto(Ab::BURROWSTRIKE);
    assert!(s.view(sk).ability(Ab::BURROWSTRIKE).on);
    let far_aim = arena_east(1200);
    s.hero(sk)
        .face_toward(far_aim)
        .cast_on(Ab::BURROWSTRIKE, far_aim)
        .until_cast();
    s.advance(0.35.s());
    s.expect_cooldown(sk, Ab::BURROWSTRIKE);
    assert_eq!(s.view(sk).pos, arena_east(550));
}

/// S11-11: Casting Sand Storm disjoints incoming attack projectiles.
#[test]
fn sand_king_sand_storm_disjoints_incoming_projectile() {
    let (mut s, [sk, lich]) = arena([
        Seat::rad(HeroId::SAND_KING)
            .learn(Ab::SAND_STORM, 1)
            .no_auto_attack(),
        Seat::dire(HeroId::LICH).east(550),
    ]);
    let (hp0, sk_id) = (s.view(sk).hp, s.view(sk).id);
    let _ = s.hero(lich).face_toward(sk).attack(sk);
    s.wait_until(1.s(), "Lich attack projectile in flight", |s| {
        s.view_of(sk)
            .projectiles
            .iter()
            .any(|p| p.target == Some(sk_id) && p.disjointable)
    });
    s.hold_and_disarm_all(&[lich], 15.s());
    s.hero(sk).cast(Ab::SAND_STORM).until_cast();
    s.advance(1.s());
    assert!(s.view(sk).hp >= hp0);
}

/// Burrowstrike stuns on contact and damages the victim when the knock-up ends.
#[test]
fn dotaoss_bug_burrowstrike_stuns_before_damage() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::arena_east;

    let (mut s, [sand_king, sven]) = TestServer::arena([
        Seat::rad(HeroId::SAND_KING)
            .level(7)
            .learn(Ab::BURROWSTRIKE, 4)
            .passive(),
        Seat::dire(HeroId::SVEN).east(180).passive(),
    ])
    .build();
    s.hero(sand_king)
        .cast_on(Ab::BURROWSTRIKE, arena_east(400))
        .until_cast();
    s.advance(66.ms());
    s.observe(sven).stunned.assert_true();
    s.observe_damage(sven)
        .by_ability(Ab::BURROWSTRIKE)
        .assert_eq(0);
    // The 0.52 s knock-up lasts ceil(0.52 × 30) = 16 ticks. Rank four deals
    // 290 magical damage against Sven's 27% resistance, rounded up to 212.
    s.advance(500.ms());
    s.observe_damage(sven)
        .by_ability(Ab::BURROWSTRIKE)
        .assert_eq(212);
}

/// Sand Storm conceals its caster immediately. Its fade delay applies after revealing actions.
#[test]
fn dotaoss_bug_sand_storm_conceals_sand_king_on_cast() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [sand_king]) = TestServer::arena([Seat::rad(HeroId::SAND_KING)
        .learn(Ab::SAND_STORM, 1)
        .item("item_phase_boots")
        .passive()])
    .build();
    s.hero(sand_king).cast(Ab::SAND_STORM).until_cast();
    s.advance(166.ms());
    s.observe(sand_king).invisible.assert_true();
    s.hero(sand_king).use_item("item_phase_boots").until_cast();
    let revealed = s.observe(sand_king);
    revealed.invisible.assert_false();
    revealed
        .has_effect(dotaoss_proto::EffectId::SAND_STORM)
        .assert_true();
    // Only a reveal makes the caster wait the 0.7 s fade delay (21 ticks).
    s.advance(700.ms());
    s.observe(sand_king).invisible.assert_true();
}
