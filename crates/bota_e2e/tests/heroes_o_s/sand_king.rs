//! Sand King (`npc_dota_hero_sand_king`) Dota 7.42 behavioral E2E tests.

use bota_core::NeutralKind;
use bota_proto::{
    AbilityId as Ab, ControlKind, DamageKind, EffectId as Ef, Fixed, HeroId, Inflictor, Vec2,
};
use bota_testkit::{ScenarioBuilder, SeatSpec, ms, secs};

const HOME: Vec2 = Vec2::from_ints(8000, 5200);

#[test]
fn sand_king_l1_stats_and_innate_match_742() {
    let (s, [sk, _foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SAND_KING).at(HOME),
            SeatSpec::dire(HeroId::PUDGE).at(HOME + Vec2::from_ints(600, 0)),
        ])
        .build();
    let v = s.view(sk);
    assert_eq!(v.attributes.strength, Fixed::from_int(23));
    assert_eq!(v.attributes.agility, Fixed::from_int(19));
    assert_eq!(v.attributes.intelligence, Fixed::from_int(17));
    assert_eq!(v.max_hp, 660);
    assert_eq!(v.max_mana, 279);
    assert_eq!(v.move_speed, Fixed::from_int(290));
    assert_eq!(v.attack_range, Fixed::from_int(150));
}

#[test]
fn burrowstrike_line_stun_spell_block_bypass_scepter_range_and_delayed_stinger_trail() {
    let (mut s, [sk, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SAND_KING)
                .at(HOME)
                .level(7)
                .learn(Ab::BURROWSTRIKE, 4),
            SeatSpec::dire(HeroId::PUDGE)
                .at(HOME + Vec2::from_ints(500, 0))
                .level(15)
                .item("item_sphere"),
        ])
        .build();
    s.hero(sk).control(sk, ControlKind::Disarm, secs(10.0));
    s.hero(foe).control(foe, ControlKind::Disarm, secs(10.0));
    let mid_creep =
        s.spawn_demo_neutral_at(sk, NeutralKind::CentaurKhan, HOME + Vec2::from_ints(250, 0));
    s.hero(sk).stun(mid_creep, secs(5.0));

    let foe_pos = s.view(foe).pos;
    let foe_hp0 = s.view(foe).hp;
    let m0 = s.checkpoint();
    s.hero(sk).cast_on(Ab::BURROWSTRIKE, foe_pos).until_cast();
    s.advance(ms(150));
    assert!(s.view(sk).pos.within(foe_pos, Fixed::from_int(64)));
    let creep_dmg = s
        .events_for(sk)
        .since(m0)
        .damaged_unit(mid_creep.id())
        .by(Inflictor::Ability(Ab::BURROWSTRIKE))
        .total();
    assert_eq!(creep_dmg, 290, "L4 Burrowstrike deals 290 to 0-MR creep");
    assert!(s.view(foe).hp < foe_hp0 - 150);
    assert!(s.view(foe).has_effect(Ef::BURROWSTRIKE_STUN));
    assert!(s.view(foe).has_effect(Ef::CAUSTIC_FINALE_ORB));
    assert!(
        s.view(foe).item_ready("item_sphere"),
        "ground-targeted Burrowstrike leaves Linken's Sphere ready"
    );

    // Scepter increases Burrowstrike cast range from 775 to 1200 and releases a 0.8s delayed Stinger trail.
    s.hero(sk).scepter().at(HOME).refresh_hero(true, true);
    s.advance(ms(50));
    let far_target = HOME + Vec2::from_ints(1150, 0);
    s.hero(sk)
        .cast_on(Ab::BURROWSTRIKE, far_target)
        .until_cast();
    s.advance(ms(200));
    assert!(
        s.view(sk).pos.within(far_target, Fixed::from_int(80)),
        "Scepter Burrowstrike reaches 1150u in a single cast"
    );

    // Scepter delayed Stinger trail without Sand Storm.
    let (mut s2, [sk2, _foe2]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SAND_KING)
                .at(HOME)
                .level(3)
                .learn(Ab::BURROWSTRIKE, 1)
                .learn(Ab::SCORPION_STRIKE, 1)
                .scepter(),
            SeatSpec::dire(HeroId::PUDGE).at(HOME + Vec2::from_ints(1500, 0)),
        ])
        .build();
    s2.hero(sk2).control(sk2, ControlKind::Disarm, secs(5.0));
    let from = s2.view(sk2).pos;
    let to = from + Vec2::from_ints(600, 0);
    let inside = s2.spawn_demo_neutral_at(
        sk2,
        NeutralKind::CentaurKhan,
        from + Vec2::from_ints(300, 175),
    );
    let outside = s2.spawn_demo_neutral_at(
        sk2,
        NeutralKind::CentaurKhan,
        from + Vec2::from_ints(300, 225),
    );
    s2.hero(sk2)
        .stun(inside, secs(5.0))
        .stun(outside, secs(5.0));
    let m_trail = s2.checkpoint();
    s2.hero(sk2).cast_on(Ab::BURROWSTRIKE, to).until_cast();
    assert!(!s2.view(sk2).has_effect(Ef::SAND_STORM));
    s2.advance(ms(700));
    assert_eq!(
        s2.events_for(sk2)
            .since(m_trail)
            .damaged_unit(inside.id())
            .kind(DamageKind::Physical)
            .count(),
        0,
        "Scepter Stinger trail has not fired before 0.8s"
    );
    s2.advance(ms(250));
    assert!(
        s2.events_for(sk2)
            .since(m_trail)
            .damaged_unit(inside.id())
            .kind(DamageKind::Physical)
            .positive()
            .any(),
        "Scepter trail fires physical Stinger hit on inside target"
    );
    assert!(s2.unit_view(inside).has_effect(Ef::SCORPION_STRIKE_SLOW));
    assert_eq!(
        s2.events_for(sk2)
            .since(m_trail)
            .damaged_unit(outside.id())
            .count(),
        0,
        "outside creep at 225u from trail untouched"
    );
}

#[test]
fn sand_storm_damages_fades_invis_l25_slow_phase_break_and_ends_on_leave() {
    let (mut s, [sk, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SAND_KING)
                .at(HOME)
                .level(25)
                .learn(Ab::BURROWSTRIKE, 4)
                .learn(Ab::SAND_STORM, 4)
                .talent("special_bonus_unique_sand_king_4")
                .item("item_phase_boots"),
            SeatSpec::dire(HeroId::PUDGE)
                .at(HOME + Vec2::from_ints(250, 0))
                .level(20),
        ])
        .build();
    s.hero(sk).control(sk, ControlKind::Disarm, secs(10.0));
    s.hero(foe).control(foe, ControlKind::Disarm, secs(10.0));

    let m0 = s.checkpoint();
    s.hero(sk)
        .cast(Ab::SAND_STORM)
        .until_effect(sk, Ef::SAND_STORM);
    assert!(!s.view(sk).is_invisible(), "not invisible before 0.7s fade");

    s.wait_until(secs(1.2), "Sand Storm fades into invisibility", |s| {
        s.view(sk).is_invisible()
    });
    assert!(
        s.events_for(foe)
            .since(m0)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::SAND_STORM))
            .any(),
        "Sand Storm deals periodic magical damage"
    );
    assert!(
        s.view(foe).has_effect(Ef::SAND_STORM_SLOW),
        "L25L talent applies Sand Storm slow/blind"
    );

    // Using Phase Boots breaks invisibility, then re-fades after 0.7s.
    s.hero(sk).use_item("item_phase_boots").until_cast();
    assert!(
        !s.view(sk).is_invisible(),
        "Phase Boots breaks Sand Storm invis"
    );
    s.wait_until(secs(1.2), "Sand Storm re-fades after Phase Boots", |s| {
        s.view(sk).is_invisible()
    });

    // Leaving Sand Storm radius ends the storm.
    s.hero(sk).at(HOME + Vec2::from_ints(1200, 0));
    s.advance(ms(100));
    assert!(
        !s.view(sk).has_effect(Ef::SAND_STORM),
        "Sand Storm ends when Sand King leaves its radius"
    );
}

#[test]
fn scorpion_strike_stinger_and_caustic_finale_death_explosion() {
    let (mut s, [sk, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SAND_KING)
                .at(HOME)
                .level(10)
                .learn(Ab::SCORPION_STRIKE, 4),
            SeatSpec::dire(HeroId::PUDGE)
                .at(HOME + Vec2::from_ints(150, 0))
                .level(15),
        ])
        .build();
    s.hero(foe).control(foe, ControlKind::Disarm, secs(10.0));
    let foe_pos = s.view(foe).pos;
    let hp0 = s.view(foe).hp;

    s.hero(sk)
        .cast_on(Ab::SCORPION_STRIKE, foe_pos)
        .until_cast();
    s.advance(ms(400));
    assert!(s.view(foe).hp < hp0 - 100);
    assert!(s.view(foe).has_effect(Ef::SCORPION_STRIKE_SLOW));
    assert!(s.view(foe).has_effect(Ef::CAUSTIC_FINALE_ORB));

    // Caustic Finale applied via attack explodes on creep death and damages nearby enemy hero.
    let (mut s2, [sk2, foe2]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SAND_KING)
                .at(HOME)
                .level(10)
                .item("item_dagon"),
            SeatSpec::dire(HeroId::PUDGE)
                .at(HOME + Vec2::from_ints(300, 0))
                .level(15),
        ])
        .build();
    s2.hero(foe2).control(foe2, ControlKind::Disarm, secs(10.0));
    let creep = s2.spawn_demo_neutral_at(sk2, NeutralKind::Kobold, HOME + Vec2::from_ints(120, 0));
    s2.hero(sk2).stun(creep, secs(10.0));
    s2.hero(sk2).attack(creep);
    s2.wait_until(secs(2.0), "attack applies Caustic Finale orb", |s| {
        s.unit_view(creep).has_effect(Ef::CAUSTIC_FINALE_ORB)
    });
    s2.hero(sk2).control(sk2, ControlKind::Disarm, secs(5.0));
    let m_exp = s2.checkpoint();
    s2.hero(sk2).use_item_on("item_dagon", creep).until_cast();
    s2.advance(ms(150));
    assert!(s2.view_of(sk2).unit(creep.id()).is_none(), "creep died");
    assert!(
        s2.events_for(foe2)
            .since(m_exp)
            .damaged(foe2)
            .by(Inflictor::Ability(Ab::CAUSTIC_FINALE))
            .any(),
        "Caustic Finale explodes on death damaging nearby enemy"
    );
}

#[test]
fn epicenter_cast_point_bkb_magical_damage_reset_and_shard_passive_pulse() {
    let (mut s, [sk, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SAND_KING)
                .at(HOME)
                .level(18)
                .learn(Ab::BURROWSTRIKE, 1)
                .learn(Ab::SAND_STORM, 1)
                .learn(Ab::SCORPION_STRIKE, 1)
                .learn(Ab::EPICENTER, 3),
            SeatSpec::dire(HeroId::PUDGE)
                .at(HOME + Vec2::from_ints(300, 0))
                .level(25)
                .item("item_black_king_bar"),
        ])
        .build();
    s.hero(sk).control(sk, ControlKind::Disarm, secs(15.0));
    s.hero(foe).control(foe, ControlKind::Disarm, secs(15.0));

    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.advance(ms(50));
    let hp_before = s.view(foe).hp;
    let bkb_ms = s.view(foe).move_speed;
    let bkb_as = s.view(foe).attack_speed;

    s.hero(sk).cast(Ab::EPICENTER);
    s.advance(secs(1.6));
    assert!(
        !s.view(sk).has_effect(Ef::EPICENTER),
        "Epicenter must not start before 2.0s cast point completes"
    );
    s.wait_until(secs(1.0), "Epicenter begins pulsing", |s| {
        s.view(sk).has_effect(Ef::EPICENTER)
    });
    s.advance(secs(0.6));
    assert_eq!(
        (s.view(foe).move_speed, s.view(foe).attack_speed),
        (bkb_ms, bkb_as),
        "Epicenter slow suppressed by BKB"
    );
    assert!(
        s.view(foe).hp < hp_before,
        "Epicenter magical damage hits BKB'd enemies in 7.42"
    );

    // ResetHero cleans active Epicenter.
    s.hero(sk).reset_hero();
    s.advance(ms(100));
    assert!(!s.view(sk).has_effect(Ef::EPICENTER));

    // Aghanim's Shard passively triggers an Epicenter pulse every 3.0s.
    s.hero(sk)
        .at(HOME)
        .level(18)
        .learn(Ab::EPICENTER, 3)
        .shard()
        .control(sk, ControlKind::Disarm, secs(10.0));
    s.hero(foe)
        .at(HOME + Vec2::from_ints(300, 0))
        .set_pools(100, 100);
    let m_sh = s.checkpoint();
    s.advance(secs(3.3));
    assert!(
        s.events_for(foe)
            .since(m_sh)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::EPICENTER))
            .any(),
        "Epicenter Shard passively pulses every 3.0s"
    );
}

#[test]
fn sand_king_burrowstrike_does_not_apply_caustic_finale_to_creeps() {
    use bota_core::NeutralKind;
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::EntityId;
    use bota_proto::EventKind;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    fn has_ability_damage(
        s: &bota_testkit::TestServer,
        seat: bota_testkit::SeatHandle,
        since: bota_testkit::Checkpoint,
        ability: AbilityId,
        target_id: EntityId,
    ) -> bool {
        s.events_for(seat).since(since).all().any(|e| {
            matches!(
                e.kind,
                EventKind::Damaged {
                    target,
                    inflictor: Some(Inflictor::Ability(ab)),
                    amount,
                    ..
                } if target == target_id && ab == ability && amount > 0
            )
        })
    }
    fn camp_neutral_id(
        s: &bota_testkit::TestServer,
        viewer: bota_testkit::SeatHandle,
        kind: NeutralKind,
        near: Vec2,
    ) -> EntityId {
        s.view_of(viewer)
            .units
            .iter()
            .filter(|u| u.neutral_creep == Some(kind.id()))
            .min_by_key(|u| u.pos.distance_squared(near))
            .expect("neutral visible to hero")
            .id
    }

    let (mut s, [sk, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::SAND_KING).at(ARENA_WEST),
            SeatSpec::dire(HeroId::AXE).at(arena_east(1200)),
        ])
        .build();
    let _ = axe;
    s.start_game();
    s.set_game_time(35 * 60);
    s.hero(sk).skills(&[(AbilityId::BURROWSTRIKE, 1)]);
    let (_frog_h, frog_pos) = s.spawn_camp_neutral(sk, NeutralKind::AncientFrog);
    s.hero(sk).at(frog_pos + Vec2::from_ints(-220, 0)).stop();
    let frog_id = camp_neutral_id(&s, sk, NeutralKind::AncientFrog, frog_pos);
    let mark = s.checkpoint();
    s.hero(sk)
        .cast_on(AbilityId::BURROWSTRIKE, frog_pos + Vec2::from_ints(100, 0))
        .until_cast();
    s.advance(ms(650));
    assert!(has_ability_damage(
        &s,
        sk,
        mark,
        AbilityId::BURROWSTRIKE,
        frog_id
    ));
    let frog = s.view_of(sk).unit(frog_id).expect("Ancient Frog visible");
    assert!(
        !frog
            .effects
            .iter()
            .any(|e| e.id == EffectId::CAUSTIC_FINALE_ORB)
    );
}

/// S11-09: Burrowstrike ending inside active Sand Storm immediately keeps invisibility.
#[test]
fn sand_king_burrowstrike_ending_inside_sand_storm_keeps_invisibility() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [sk, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SAND_KING)
                .at(ARENA_WEST)
                .level(2)
                .learn(AbilityId::BURROWSTRIKE, 1)
                .learn(AbilityId::SAND_STORM, 1),
            SeatSpec::dire(HeroId::AXE).at(Vec2::from_ints(9600, 5000)),
        ])
        .build();
    s.hold_and_disarm_all(&[sk, axe], secs(15.0));

    s.hero(sk).cast(AbilityId::SAND_STORM).until_cast();
    s.advance(secs(1.0));
    assert!(s.view(sk).has_effect(EffectId::SAND_STORM) && s.view(sk).is_invisible());

    let landing = Vec2::from_ints(8180, 5000);
    s.hero(sk).face_toward(landing);
    s.hero(sk)
        .cast_on(AbilityId::BURROWSTRIKE, landing)
        .until_cast();
    s.advance(secs(0.35));
    assert!(s.view(sk).pos.x.to_int() >= 8150 && s.view(sk).has_effect(EffectId::SAND_STORM));
    assert!(s.view(sk).is_invisible());
}

/// S11-10: Alt-cast Burrowstrike casts immediately past range and clamps to rank-1 550u.
#[test]
fn sand_king_burrowstrike_alt_cast_casts_immediately_without_walking() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [sk, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SAND_KING)
                .at(ARENA_WEST)
                .learn(AbilityId::BURROWSTRIKE, 1),
            SeatSpec::dire(HeroId::AXE).at(Vec2::from_ints(9600, 5000)),
        ])
        .build();
    s.hold_and_disarm_all(&[sk, axe], secs(15.0));

    s.hero(sk).toggle_auto(AbilityId::BURROWSTRIKE);
    assert!(s.view(sk).ability(AbilityId::BURROWSTRIKE).on);

    let far_aim = Vec2::from_ints(9200, 5000);
    s.hero(sk).face_toward(far_aim);
    s.hero(sk)
        .cast_on(AbilityId::BURROWSTRIKE, far_aim)
        .until_cast();
    s.advance(secs(0.35));
    let moved_x = s.view(sk).pos.x.to_int() - ARENA_WEST.x.to_int();
    assert!(
        s.view(sk)
            .ability_cooldown_remaining(AbilityId::BURROWSTRIKE)
            > secs(0.0)
    );
    assert!((moved_x - 550).abs() <= 15);
}

/// S11-11: Casting Sand Storm disjoints incoming attack projectiles.
#[test]
fn sand_king_sand_storm_disjoints_incoming_projectile() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [sk, lich]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SAND_KING)
                .at(ARENA_WEST)
                .learn(AbilityId::SAND_STORM, 1),
            SeatSpec::dire(HeroId::LICH).at(Vec2::from_ints(8550, 5000)),
        ])
        .build();
    s.hold_and_disarm_all(&[sk], secs(15.0));

    let hp_before = s.view(sk).hp;
    let sk_id = s.view(sk).id;
    s.hero(lich).face_toward(sk);
    s.hero(lich).attack(sk);
    s.wait_until(secs(1.0), "Lich attack projectile in flight", |s| {
        s.view_of(sk)
            .projectiles
            .iter()
            .any(|p| p.target == Some(sk_id) && p.disjointable)
    });

    s.hold_and_disarm_all(&[lich], secs(15.0));
    s.hero(sk).cast(AbilityId::SAND_STORM).until_cast();
    s.advance(secs(1.0));
    assert!(s.view(sk).hp >= hp_before);
}
