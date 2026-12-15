//! Mirana (`npc_dota_hero_mirana`, Dota 7.42a) black-box causal E2E tests.

use dotaoss_proto::{
    AbilityId as Ab, ControlKind, CreepTier, EffectId as Ef, Fixed, HeroId, Inflictor, ItemId,
    StatusFlags as Sf, TalentSlot, Team, UnitKind, Vec2,
};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Seat, SeatHandle, TestServer, arena_east};

use dotaoss_scenarios::helpers::{
    ab_amounts, arena_facing, arena_passive, passive_vs_pudge, rad, wait_ab_hit,
};

fn mirana_p(lvl: u8, skills: &[(Ab, u8)], dx: i32) -> (TestServer, [SeatHandle; 2]) {
    passive_vs_pudge(HeroId::MIRANA, lvl, skills, dx)
}

#[test]
fn mirana_starstorm_primary_secondary_bkb_and_talents() {
    let (mut s, [mirana, foe]) = mirana_p(20, &[(Ab::STARFALL, 4)], 300);

    let mark = s.checkpoint();
    s.hero(mirana).cast(Ab::STARFALL).until_cast();
    s.wait_until(2.s(), "Starstorm primary and secondary hit foe", |s| {
        ab_amounts(s, mirana, mark, foe, Ab::STARFALL).len() >= 2
    });
    let ev = s.events_for(mirana).since(mark);
    let cast_t = ev.casts().ability(Ab::STARFALL).first_time().unwrap();
    let hits = ev.damaged(foe).by_ability(Ab::STARFALL);
    let times = hits.times();
    assert!(times.len() == 2 && times[0] > cast_t && times[1] > times[0]);
    // 300 primary, 80% secondary. Round each magical hit up separately.
    let keep = 10000 - s.view(foe).magic_resist_bp();
    assert_eq!(
        hits.amounts(),
        [300, 240].map(|raw| (raw * keep + 9999) / 10000)
    );

    // L10R (-2s CD -> 10s) & L20R (+150 damage) + 7.42a BKB magical damage check.
    s.hero(mirana)
        .talent(TalentSlot(1))
        .talent(TalentSlot(5))
        .refresh_hero(true, true);
    s.activate_bkb(foe);
    let bkb_mark = s.checkpoint();
    s.hero(mirana).cast(Ab::STARFALL).until_cast();
    // On the 30 Hz tick grid the duration is exact.
    assert_eq!(
        s.view(mirana).ability_cooldown_remaining(Ab::STARFALL),
        10.s(),
        "L10R 10s CD"
    );
    wait_ab_hit(&mut s, mirana, bkb_mark, foe, Ab::STARFALL, 2.s());
}

#[test]
fn mirana_sacred_arrow_distance_scaling_creep_instakill_bkb_scepter_and_l25() {
    let (mut s, [mirana, foe]) = mirana_p(25, &[(Ab::STARFALL, 4), (Ab::SACRED_ARROW, 4)], 1200);

    let foe_pos = s.view(foe).pos;
    assert!(
        s.hero(mirana)
            .cast_on(Ab::SACRED_ARROW, foe_pos)
            .until_hit_on(foe)
            .damaged(foe)
            .by_ability(Ab::SACRED_ARROW)
            .total()
            >= 320
    );
    s.expect_status(foe, Sf::STUNNED);

    // Non-ancient creep is instantly killed by Sacred Arrow.
    let creep_pos = arena_east(350);
    let creep = s.spawn_demo_melee_creep(mirana, Team::Dire, creep_pos);
    s.hero(mirana)
        .refresh_hero(true, true)
        .cast_on(Ab::SACRED_ARROW, creep_pos)
        .until_cast();
    s.wait_gone(creep);

    // 7.42a BKB: arrow deals Magical damage without stunning; Scepter adds Starstorm; L25R fires 3 arrows.
    s.hero(mirana)
        .scepter()
        .talent(TalentSlot(7))
        .refresh_hero(true, true);
    s.wait_status_end(foe, Sf::STUNNED);
    s.activate_bkb(foe);

    let bkb_mark = s.checkpoint();
    s.hero(mirana)
        .cast_on(Ab::SACRED_ARROW, foe_pos)
        .until_cast();
    assert_eq!(
        s.view_of(mirana)
            .projectiles
            .iter()
            .filter(|p| p.inflictor == Some(Inflictor::Ability(Ab::SACRED_ARROW)))
            .count(),
        3
    );
    wait_ab_hit(&mut s, mirana, bkb_mark, foe, Ab::SACRED_ARROW, 2.5.s());
    s.expect_no_status(foe, Sf::STUNNED);
}

#[test]
fn mirana_leap_respects_root_and_applies_distance_and_attack_speed_talents() {
    let (mut s, [mirana, foe]) = mirana_p(20, &[(Ab::LEAP, 4)], 500);

    s.hero(foe).control(mirana, ControlKind::Root, 1.2.s());
    s.hero(mirana).try_cast(Ab::LEAP).expect_any_rejected();
    s.wait_status_end(mirana, Sf::ROOTED);

    // L10L (+150 distance) + L15L (+100 AS): leaps ~800u forward and grants MS + AS buff.
    s.hero(mirana)
        .talent(TalentSlot(0))
        .talent(TalentSlot(2))
        .refresh_hero(true, true);
    let (start_pos, as_before, ms_before) = (
        s.view(mirana).pos,
        s.view(mirana).attack_speed,
        s.view(mirana).move_speed.to_int(),
    );
    s.hero(mirana).cast(Ab::LEAP).until_cast();
    s.advance(0.8.s());
    let end_pos = s.view(mirana).pos;
    assert!(
        (end_pos.x - start_pos.x).to_int().abs() + (end_pos.y - start_pos.y).to_int().abs() >= 650
    );
    assert!(
        s.view(mirana).attack_speed >= as_before + 180
            && s.view(mirana).move_speed.to_int() > ms_before
    );
}

#[test]
fn mirana_shard_leaps_stack_three_temporary_quiver_charges_until_buff_expires() {
    let (mut s, [mirana, _]) = mirana_p(7, &[(Ab::LEAP, 1)], 2000);
    s.hero(mirana).shard().refresh_hero(true, true);
    assert_eq!(s.view(mirana).ability_charges(Ab::CELESTIAL_QUIVER), 3);

    for expected in [6u8, 9] {
        s.hero(mirana).cast(Ab::LEAP).until_cast();
        s.wait_until(1.s(), "Leap grants temporary quiver charges", |s| {
            s.view(mirana).forced.is_none()
                && s.view(mirana).ability_charges(Ab::CELESTIAL_QUIVER) == expected
        });
    }
    s.wait_charges(mirana, Ab::CELESTIAL_QUIVER, 3);
}

#[test]
fn mirana_celestial_quiver_innate_charges_level_scaling_break_and_l20() {
    let (mut s, [mirana, foe]) = arena_facing([
        Seat::rad(HeroId::MIRANA)
            .level(20)
            .talent(TalentSlot(4))
            .held(),
        Seat::dire(HeroId::PUDGE).east(350).passive(),
    ]);
    s.hero(mirana).toggle_auto(Ab::CELESTIAL_QUIVER);

    let mark = s.checkpoint();
    s.hero(mirana).attack(foe);
    wait_ab_hit(&mut s, mirana, mark, foe, Ab::CELESTIAL_QUIVER, 2.s());
    s.hero(mirana).hold();
    // 5 + 3*20 + 50 (L20L) = 115 raw Magical -> ~84 through Pudge's 27% MR.
    assert!(ab_amounts(&s, mirana, mark, foe, Ab::CELESTIAL_QUIVER)[0] >= 75);

    // While Broken, Celestial Quiver must NOT proc.
    let foe_spot = s.view(foe).pos;
    s.hero(foe).at(arena_east(1200)).hold();
    s.break_passives(mirana, 4.s());
    s.hero(foe).at(foe_spot).hold();
    s.measure(mirana, |s| {
        s.hero(mirana).attack(foe).until_hit();
    })
    .damaged(foe)
    .by_ability(Ab::CELESTIAL_QUIVER)
    .assert_none();
}

#[test]
fn mirana_moonlight_shadow_global_invis_fade_refade_talents_and_reset() {
    let (mut s, [mirana, _]) = mirana_p(25, &[(Ab::MOONLIGHT_SHADOW, 3)], 500);
    s.hero(mirana).talent(TalentSlot(3)).talent(TalentSlot(6));

    let (ev_before, ms_before) = (s.view(mirana).evasion, s.view(mirana).move_speed.to_int());
    s.hero(mirana).cast(Ab::MOONLIGHT_SHADOW).until_cast();
    // Dota 7.42a: bonus movement speed activates only once invisible (after the fade delay).
    assert!(s.view(mirana).move_speed.to_int() == ms_before && s.view(mirana).evasion > ev_before);
    s.expect_no_status(mirana, Sf::INVISIBLE);
    // On the 30 Hz tick grid the duration is exact.
    assert_eq!(
        s.view(mirana)
            .ability_cooldown_remaining(Ab::MOONLIGHT_SHADOW),
        70.s(),
        "L25L 70s CD"
    );

    s.wait_status(mirana, Sf::INVISIBLE);
    assert!(s.view(mirana).move_speed.to_int() > ms_before);
    s.hero(mirana)
        .learn(Ab::STARFALL, 1)
        .cast(Ab::STARFALL)
        .until_cast();
    s.expect_no_status(mirana, Sf::INVISIBLE);
    s.wait_status(mirana, Sf::INVISIBLE);

    s.hero(mirana).reset_hero();
    s.expect_no_effect(mirana, Ef::MOONLIGHT_SHADOW);
    s.expect_no_status(mirana, Sf::INVISIBLE);
}

#[test]
fn mirana_celestial_quiver_empowers_items_only_on_its_own_attack() {
    // Desolator reduces armor by 6 normally, and by 7.2 (120% potency) on Celestial Quiver attacks.
    for (auto_cast, manual, empowered) in [
        (false, false, false),
        (true, false, true),
        (false, true, true),
    ] {
        let (mut s, [mirana, foe]) = arena_facing([
            Seat::rad(HeroId::MIRANA).item(ItemId::DESOLATOR).held(),
            Seat::dire(HeroId::PUDGE).east(350).passive(),
        ]);
        if auto_cast {
            s.hero(mirana).toggle_auto(Ab::CELESTIAL_QUIVER);
        }
        let base_armor = s.view(foe).armor;
        if manual {
            s.hero(mirana)
                .cast_on(Ab::CELESTIAL_QUIVER, foe)
                .until_hit_on(foe);
        } else {
            s.hero(mirana).attack(foe).until_hit();
        }
        let expected = if empowered {
            Fixed::from_ratio(72, 10)
        } else {
            Fixed::from_int(6)
        };
        assert_eq!(base_armor - s.view(foe).armor, expected);
    }
}

#[test]
fn mirana_celestial_quiver_autocast_leaves_tower_attacks_unempowered() {
    let (mut s, [mirana, _]) = TestServer::arena([
        Seat::rad(HeroId::MIRANA).item(ItemId::DESOLATOR).held(),
        Seat::dire(HeroId::PUDGE).east(1500).passive(),
    ])
    .build();
    let tower = s.nearest_tower(mirana, Team::Dire, ARENA_WEST);
    let t_pos = s.unit_view(tower).pos;
    s.hero(mirana)
        .at(t_pos - Vec2::from_ints(350, 0))
        .hold()
        .toggle_auto(Ab::CELESTIAL_QUIVER);

    let (base_armor, charges_before) = (
        s.unit_view(tower).armor,
        s.view(mirana).ability_charges(Ab::CELESTIAL_QUIVER),
    );
    s.hero(mirana).attack(tower).until_hit();
    assert_eq!(
        s.view(mirana).ability_charges(Ab::CELESTIAL_QUIVER),
        charges_before
    );
    assert_eq!(base_armor - s.unit_view(tower).armor, Fixed::from_int(6));
}

#[test]
fn mirana_moonlight_shadow_amplifies_only_the_casters_attacks_and_spells() {
    let (mut s, [mirana, foe, ally]) = arena_passive([
        rad(HeroId::MIRANA, 18, &[(Ab::MOONLIGHT_SHADOW, 3)]).item(ItemId::DAGON),
        Seat::dire(HeroId::PUDGE).east(400),
        Seat::rad(HeroId::PUDGE)
            .offset(200, 150)
            .item(ItemId::DAGON),
    ]);

    let zap = |s: &mut TestServer, caster| {
        s.hero(foe).refresh_hero(false, true);
        s.hero(caster)
            .use_item_on(ItemId::DAGON, foe)
            .until_hit_on(foe)
            .damaged(foe)
            .by_item(ItemId::DAGON)
            .amounts()[0]
    };
    let (mirana_base, ally_base) = (zap(&mut s, mirana), zap(&mut s, ally));

    s.hero(mirana)
        .refresh_hero(true, true)
        .cast(Ab::MOONLIGHT_SHADOW)
        .until_cast();
    s.hero(ally).refresh_hero(true, true);
    s.expect_effect(mirana, Ef::MOONLIGHT_SHADOW);
    s.expect_effect(ally, Ef::MOONLIGHT_SHADOW);

    let (mirana_amp, ally_amp) = (zap(&mut s, mirana), zap(&mut s, ally));
    assert!(mirana_amp > mirana_base + 30 && ally_amp == ally_base);
}

#[test]
fn mirana_scepter_arrow_only_storms_visible_enemies_along_the_primary_path() {
    let (mut s, [mirana, foe, hidden]) = TestServer::arena([
        rad(
            HeroId::MIRANA,
            25,
            &[(Ab::STARFALL, 4), (Ab::SACRED_ARROW, 4)],
        )
        .scepter()
        .talent(TalentSlot(7)),
        Seat::dire(HeroId::PUDGE).east(400),
        Seat::dire(HeroId::PUDGE)
            .offset(200, 350)
            .item(ItemId::SHADOW_BLADE),
    ])
    .with_fog()
    .passive()
    .build();

    s.hero(hidden)
        .use_item(ItemId::SHADOW_BLADE)
        .until_completed();
    s.wait_status(hidden, Sf::INVISIBLE);
    assert!(s.entity_of(mirana, foe).is_some() && s.entity_of(mirana, hidden).is_none());

    let (mark, foe_pos) = (s.checkpoint(), s.view(foe).pos);
    s.hero(mirana)
        .cast_on(Ab::SACRED_ARROW, foe_pos)
        .until_hit();
    s.advance(0.3.s());
    assert!(!ab_amounts(&s, foe, mark, foe, Ab::STARFALL).is_empty());
    assert!(ab_amounts(&s, hidden, mark, hidden, Ab::STARFALL).is_empty());
}

#[test]
fn mirana_sacred_arrow_impact_leaves_vision_for_3110_ms() {
    let origin = Vec2::from_ints(8500, 8500);
    let (mut s, [mirana, foe]) = TestServer::arena([
        rad(HeroId::MIRANA, 4, &[(Ab::SACRED_ARROW, 1)]).at(origin),
        Seat::dire(HeroId::PUDGE).at(origin + Vec2::from_ints(2000, 0)),
    ])
    .with_fog()
    .day()
    .passive()
    .build();
    assert!(s.entity_of(mirana, foe).is_none());

    let impact = s.view(foe).pos;
    s.hero(mirana)
        .cast_on(Ab::SACRED_ARROW, impact)
        .until_cast();
    s.wait_status(foe, Sf::STUNNED);
    let impact_at = s.game_time();
    assert!(s.entity_of(mirana, foe).is_some());
    s.advance(2.9.s());
    assert!(s.entity_of(mirana, foe).is_some());
    s.wait_until(0.6.s(), "Impact vision expires at 3.11s", |s| {
        s.entity_of(mirana, foe).is_none()
    });
    // 3.11 s of impact vision covers 93 complete frames.
    assert_eq!(
        dotaoss_scenarios::frames(s.game_time() - impact_at),
        3110 * 30 / 1000
    );
}

#[test]
fn starstorm_retargets_its_second_meteor_when_the_first_target_dies() {
    let (mut s, [mirana, axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::MIRANA).learn(Ab::STARFALL, 1),
        Seat::dire(HeroId::AXE).east(100).pools(1, 100),
        Seat::dire(HeroId::SVEN).east(240),
    ])
    .build();
    let log = s.measure(mirana, |s| {
        s.hero(mirana).cast(Ab::STARFALL).until_cast();
        s.advance(2.2.s());
    });
    log.deaths().of_seat(axe).assert_any();
    assert_eq!(log.damaged(sven).by_ability(Ab::STARFALL).count(), 2);
}

#[test]
fn mirana_sacred_arrow_creep_kill_does_not_deal_overkill_pure_damage_to_fatal_bonds() {
    let (mut s, [mirana, warlock, axe]) = TestServer::arena([
        Seat::rad(HeroId::MIRANA).learn(Ab::SACRED_ARROW, 1),
        Seat::rad(HeroId::WARLOCK)
            .offset(0, 200)
            .learn(Ab::FATAL_BONDS, 4),
        Seat::dire(HeroId::AXE).offset(300, 150),
    ])
    .build();
    let creep = s.spawn_demo_lane_creep(
        mirana,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        arena_east(300),
    );
    s.hero(warlock)
        .cast_on(Ab::FATAL_BONDS, creep)
        .until_effect(axe, Ef::FATAL_BONDS)
        .at(arena_east(-1500));
    let (axe_hp0, creep_pos) = (s.view(axe).hp, s.unit_view(creep).pos);
    s.hero(mirana).cast_on(Ab::SACRED_ARROW, creep_pos);
    s.wait_gone(creep);
    s.advance(70.ms());
    assert_eq!((axe_hp0 - s.view(axe).hp).max(0), 0);
}

/// [Track 2 / Run #1 C0119] Mirana Moonlight Shadow must NOT grant +15% bonus MS during fade delay.
///
/// - Dota `7.42a`: Moonlight Shadow's bonus MS activates only once invisible (after the 2.0s/1.5s fade delay).
/// - `DotaOSS`: grants the bonus MS immediately on cast while still fading.
/// - Root cause: `crates/dotaoss_server/src/game/systems/mirana.rs:600`.
#[test]
fn dotaoss_bug_mirana_moonlight_shadow_no_speed_bonus_during_fade() {
    use dotaoss_scenarios::helpers::ab_key as ab;
    use dotaoss_scenarios::helpers::hero_key as hero;
    use dotaoss_testkit::ARENA_WEST;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [mirana, _axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_mirana"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("mirana_invis"), 1)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(800)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    let base_ms = s.observe(mirana).move_speed.into_inner();
    s.hero(mirana).cast(ab("mirana_invis"));
    // 0.8s after cast: still inside Lv1 2.0s fade delay (not invisible yet).
    s.advance(0.8.s());

    s.observe(mirana).invisible.assert_false();
    s.observe(mirana).move_speed.assert_eq(base_ms);
}

/// Dota gives Sacred Arrow bonus damage for the victim's distance at impact.
/// `crates/dotaoss_server/src/game/systems/mirana.rs:765` uses the distance to hull contact.
#[test]
fn dotaoss_bug_sacred_arrow_damage_scales_with_distance_to_victim() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::arena_east;

    let (mut s, [mirana, sven]) = TestServer::arena([
        Seat::rad(HeroId::MIRANA)
            .level(7)
            .learn(Ab::SACRED_ARROW, 4)
            .passive(),
        Seat::dire(HeroId::SVEN).level(18).east(130).passive(),
    ])
    .facing_each_other()
    .build();
    s.hero(mirana)
        .cast_on(Ab::SACRED_ARROW, arena_east(400))
        .until_cast();
    s.advance(500.ms());
    s.observe_damage(sven)
        .by_ability(Ab::SACRED_ARROW)
        .assert_ge(260);
}
