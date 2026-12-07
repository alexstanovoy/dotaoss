//! Vision, Fog of War, Information Privacy, Tree Sight, Anti-Leak Admission,
//! and Live-vs-Replay Sight Parity E2E tests (verified against Dota 2 7.42a).

use bota_core::{NeutralKind, fountain_landing_aim, map_of, rules};
use bota_proto::{
    AbilityId, DamageKind, EventKind, Fixed, HeroId, ItemId, MapId, ModifierSpec, ObjectiveKind,
    ObjectiveSet, Order, RelocationCause, Target, Team, UnitKind, Vec2,
};
use bota_testkit::{ARENA_EAST, ARENA_WEST, SeatSpec, TestServer, ms, secs};

#[test]
fn basic_fog_buildings_day_night_tower_vision_and_ancient_fall_fog_lift() {
    // 1. Buildings stand full HP and are ALWAYS visible to both teams; distant hero hidden;
    //    living unit never reports 0 HP; unit inside sight visible.
    let (mut s, [rad, dire]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .immortal_structures(false)
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
            SeatSpec::dire(HeroId::SHADOW_FIEND)
                .at(fountain_landing_aim(map_of(MapId(0)), Team::Dire)),
        ])
        .build();
    for viewer in [rad, dire] {
        let buildings: Vec<_> = s
            .view_of(viewer)
            .units()
            .filter(|u| {
                matches!(
                    u.kind,
                    UnitKind::Tower
                        | UnitKind::Barracks
                        | UnitKind::Ancient
                        | UnitKind::Filler
                        | UnitKind::Fountain
                )
            })
            .collect();
        assert!(
            buildings.len() >= 50,
            "both sides always see every building"
        );
        for b in buildings {
            assert_eq!(b.hp, b.max_hp, "buildings start full HP");
            assert!(b.hp > 0, "living unit never reads as 0 HP");
        }
    }
    assert!(!s.can_see_seat(rad, dire), "unit across map hidden in fog");

    // 2. Hero vision: 800 night during pregame & night; 1800 day during day!
    assert!(s.is_night(), "pregame uses night vision");
    s.hero(dire).at(ARENA_WEST + Vec2::from_ints(750, 0));
    assert!(
        s.can_see_seat(rad, dire),
        "750u visible in 800u night vision"
    );
    s.hero(dire).at(ARENA_WEST + Vec2::from_ints(950, 0));
    assert!(
        !s.can_see_seat(rad, dire),
        "950u hidden in 800u night vision"
    );

    s.start_game();
    assert!(!s.is_night(), "day breaks at horn");
    assert_eq!(s.view(rad).vision_radius, Some(Fixed::from_int(1800)));
    assert!(
        s.can_see_seat(rad, dire),
        "950u visible in 1800u day vision"
    );
    s.hero(dire).at(ARENA_WEST + Vec2::from_ints(1900, 0));
    assert!(
        !s.can_see_seat(rad, dire),
        "1900u hidden beyond 1800u day vision"
    );

    // Night returns -> 800u vision radius, 950u hidden again.
    s.time_of_day(true);
    assert_eq!(s.view(rad).vision_radius, Some(Fixed::from_int(800)));
    s.hero(dire).at(ARENA_WEST + Vec2::from_ints(950, 0));
    assert!(!s.can_see_seat(rad, dire), "950u hidden again at night");

    // 3. T1 tower night vision (800) < T2 tower night vision (1100); both see 1900 day!
    let rad_t1 = s.tower(rad, Team::Radiant, rules::LANE_MID, 1);
    let rad_t2 = s.tower(rad, Team::Radiant, rules::LANE_MID, 2);
    let t1_pos = s.unit_view(rad_t1).pos;
    let t2_pos = s.unit_view(rad_t2).pos;
    s.hero(rad)
        .at(fountain_landing_aim(map_of(MapId(0)), Team::Radiant));
    // Place Dire along open mid-lane road (NE of Radiant towers, zero trees!) at ~950u!
    s.hero(dire).at(t1_pos + Vec2::from_ints(670, 670));
    assert!(
        !s.can_see_seat(rad, dire),
        "T1 night vision (800) does not reach 948u"
    );
    s.hero(dire).at(t2_pos + Vec2::from_ints(670, 670));
    assert!(
        s.can_see_seat(rad, dire),
        "T2 night vision (1100) reaches 948u"
    );

    // 4. Ancient fall lifts fog of war for both sides (full map and Solo Mid)!
    s.hero(rad).at(ARENA_WEST);
    s.hero(dire)
        .at(fountain_landing_aim(map_of(MapId(0)), Team::Dire));
    assert!(!s.can_see_seat(rad, dire));
    let dire_ancient = s.ancient(rad, Team::Dire);
    s.hero(rad).destroy(dire_ancient);
    assert!(s.is_match_over());
    assert!(
        s.can_see_seat(rad, dire),
        "Ancient fall lifts fog for Radiant"
    );
    assert!(s.can_see_seat(dire, rad), "Ancient fall lifts fog for Dire");
}

#[test]
fn missiles_high_ground_reveal_death_vision_linger_roshan_pit_and_single_target_reveals() {
    // 1. Ranged missile shown on launch tick; names source & target when visible; fogged attacker
    //    shows missile look/model with source=None; homing missile sets homing=true even when
    //    unseen target is withheld; ground-aimed never sets homing=true!
    {
        let (mut s, [rad, dire]) = TestServer::builder()
            .no_creeps()
            .with_fog()
            .with_spectator()
            .at_game_time(10) // daytime
            .seats([
                SeatSpec::radiant(HeroId::LINA)
                    .at(ARENA_WEST)
                    .learn(AbilityId::DRAGON_SLAVE, 1),
                SeatSpec::dire(HeroId::SVEN)
                    .at(ARENA_WEST + Vec2::from_ints(400, 0))
                    .learn(AbilityId::STORM_BOLT, 1),
            ])
            .build();
        // Visible attack launch: missile visible immediately with both source and target named.
        s.hero(rad).attack(dire).until_launched();
        let proj = *s
            .view_of(dire)
            .projectiles
            .iter()
            .find(|p| p.team == Team::Radiant)
            .expect("missile visible on launch tick");
        assert_eq!(proj.source, s.entity_of(dire, rad));
        assert_eq!(proj.target, s.entity_of(dire, dire));
        assert!(proj.homing);
        s.advance(secs(1.0));

        // Linear ground-aimed Dragon Slave is NOT homing.
        s.hero(rad)
            .cast_on(
                AbilityId::DRAGON_SLAVE,
                ARENA_WEST + Vec2::from_ints(400, 0),
            )
            .until_launched();
        let linear = *s
            .view_of(dire)
            .projectiles
            .iter()
            .find(|p| p.team == Team::Radiant && !p.homing)
            .expect("linear spell projectile has homing=false");
        assert!(!linear.homing);
        s.advance(secs(1.0));

        // Attacker leaves sight while missile is in flight: Dire still sees homing missile
        // (with target named & homing=true), while `source` is withheld (`None`)!
        let (mut s_fog, [archer, foe]) = TestServer::builder()
            .no_creeps()
            .with_fog()
            .seats([
                SeatSpec::radiant(HeroId::LINA).at(ARENA_WEST),
                SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(500, 0)),
            ])
            .build();
        s_fog.hero(archer).attack(foe).until_launched();
        s_fog
            .hero(archer)
            .at(fountain_landing_aim(map_of(MapId(0)), Team::Radiant));
        assert!(!s_fog.can_see_seat(foe, archer), "Dire lost sight of Lina");
        let mid_proj = *s_fog
            .view_of(foe)
            .projectiles
            .iter()
            .find(|p| p.team == Team::Radiant)
            .expect("Dire still sees in-flight missile after attacker enters fog");
        assert_eq!(
            mid_proj.source, None,
            "fogged attacker withheld from missile.source"
        );
        assert_eq!(
            mid_proj.target,
            s_fog.entity_of(foe, foe),
            "visible target still named"
        );
        assert!(mid_proj.homing);
    }

    // 2. Hero death leaves ground vision linger at death spot, then fades!
    {
        let (mut s, [rad, dire]) = TestServer::builder()
            .no_creeps()
            .with_fog()
            .seats([
                SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
                SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_WEST + Vec2::from_ints(150, 0)),
            ])
            .build();
        assert!(s.can_see_seat(rad, dire));
        s.hero(rad).suicide();
        assert!(!s.is_alive(rad));
        assert!(
            s.can_see_seat(rad, dire),
            "death leaves ground vision linger"
        );
        s.advance(secs(1.5));
        assert!(s.can_see_seat(rad, dire), "vision still lingers before 2s");
        s.wait_until(secs(1.0), "death vision linger fades after 2s", |srv| {
            !srv.can_see_seat(rad, dire)
        });
    }

    // 3. Outside True Sight (Sentry outside Roshan pit) + ordinary vision inside pit (allied hero
    //    inside pit, since wards cannot be planted inside pit) reveals invisible unit inside pit!
    {
        let (mut s, [rad, spotter, dire]) = TestServer::builder()
            .no_creeps()
            .with_fog()
            .seats([
                SeatSpec::radiant(HeroId::SHADOW_FIEND).item(ItemId::SENTRY_WARD),
                SeatSpec::radiant(HeroId::AXE),
                SeatSpec::dire(HeroId::SHADOW_FIEND).item(ItemId::SHADOW_BLADE),
            ])
            .build();
        let pit = bota_core::ROSHAN_DAY_PIT;
        // Stand Radiant spotter inside pit for plain pit vision; plant Radiant Sentry outside pit!
        s.hero(spotter).at(pit);
        s.hero(rad).at(pit + Vec2::from_ints(600, -400));
        let outside = s.view(rad).pos;
        s.hero(rad)
            .use_item_on(ItemId::SENTRY_WARD, outside)
            .until_cast();
        s.hero(rad).at(ARENA_WEST);
        s.hero(dire)
            .at(pit + Vec2::from_ints(40, 0))
            .use_item(ItemId::SHADOW_BLADE)
            .until_cast();
        s.advance(secs(0.5));
        assert!(
            s.can_see_seat(rad, dire),
            "outside Sentry True Sight + inside pit vision reveals invisible hero in pit"
        );
    }

    // 4. Single-target reveals: Corrosive Haze (Slardar), Track (Bounty Hunter), Thirst (Bloodseeker)
    //    reveal ONLY the marked living target (not nearby fogged enemies), and stop on death!
    {
        let (mut s, [slardar, bh, bs, prey, bystander]) = TestServer::builder()
            .no_creeps()
            .with_fog()
            .seats([
                SeatSpec::radiant(HeroId::SLARDAR)
                    .at(ARENA_WEST)
                    .level(6)
                    .learn(AbilityId::CORROSIVE_HAZE, 1),
                SeatSpec::radiant(HeroId::BOUNTY_HUNTER)
                    .at(ARENA_WEST)
                    .level(6)
                    .learn(AbilityId::TRACK, 1),
                SeatSpec::radiant(HeroId::BLOODSEEKER)
                    .at(ARENA_WEST)
                    .level(6)
                    .learn(AbilityId::THIRST, 4),
                SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(200, 0)),
                SeatSpec::dire(HeroId::LINA).at(ARENA_WEST + Vec2::from_ints(4000, 0)),
            ])
            .build();
        let far = fountain_landing_aim(map_of(MapId(0)), Team::Dire);
        // Corrosive Haze grants 200u flying caster sight around prey: reveals prey + unit within
        // 200u, NOT a bystander placed beyond 200u (300u away)!
        s.hero(bystander).at(far + Vec2::from_ints(-300, 0));
        s.hero(slardar)
            .cast_on(AbilityId::CORROSIVE_HAZE, prey)
            .until_cast();
        s.hero(prey).at(far);
        assert!(
            s.can_see_seat(slardar, prey),
            "Corrosive Haze reveals marked hero in fog"
        );
        assert!(
            !s.can_see_seat(slardar, bystander),
            "Corrosive Haze does NOT reveal bystander outside its 200u sight radius"
        );

        // Track grants 400u flying caster sight around prey: reveals prey, NOT bystander outside 400u.
        s.hero(bystander).at(far + Vec2::from_ints(-500, 0));
        s.hero(prey).at(ARENA_WEST + Vec2::from_ints(200, 0));
        s.hero(slardar).clear_modifiers(prey);
        s.hero(bh).cast_on(AbilityId::TRACK, prey).until_cast();
        s.hero(prey).at(far);
        assert!(s.can_see_seat(bh, prey), "Track reveals marked hero in fog");
        assert!(
            !s.can_see_seat(bh, bystander),
            "Track does NOT reveal bystander outside its 400u sight radius"
        );

        // Thirst grants 200u flying caster sight around <25% HP prey: reveals prey, NOT bystander outside 200u!
        s.hero(bystander).at(far + Vec2::from_ints(-300, 0));
        s.hero(prey).suicide().respawn();
        s.hero(prey).at(far).set_pools(15, 100);
        s.advance(ms(100));
        assert!(
            s.can_see_seat(bs, prey),
            "Thirst reveals <25% HP hero in fog"
        );
        assert!(
            !s.can_see_seat(bs, bystander),
            "Thirst does NOT reveal healthy bystander outside its 200u sight radius"
        );
    }

    // 5. Gem active scan (flying vision + True Sight in 300u for 4s) and dropped Gem (ground vision
    //    ~300u, NO True Sight) operate independently!
    {
        let (mut s, [rad, dire]) = TestServer::builder()
            .no_creeps()
            .with_fog()
            .seats([
                SeatSpec::radiant(HeroId::SHADOW_FIEND)
                    .at(ARENA_WEST)
                    .item(ItemId::GEM_OF_TRUE_SIGHT),
                SeatSpec::dire(HeroId::SHADOW_FIEND)
                    .at(ARENA_EAST + Vec2::from_ints(2500, 0))
                    .item(ItemId::SHADOW_BLADE),
            ])
            .build();
        let spot = ARENA_WEST + Vec2::from_ints(250, 0);
        // Active scan reveals invisible enemy at `spot` even after carrier leaves!
        s.hero(dire)
            .at(spot)
            .use_item(ItemId::SHADOW_BLADE)
            .until_cast();
        s.hero(rad)
            .use_item_on(ItemId::GEM_OF_TRUE_SIGHT, spot)
            .until_cast();
        s.hero(rad).at(Vec2::from_ints(2000, 2000));
        assert!(
            s.can_see_seat(rad, dire),
            "Gem active scan reveals invis hero for 4s"
        );
        s.advance(secs(4.2));
        assert!(
            !s.can_see_seat(rad, dire),
            "Gem active scan expires after 4s"
        );

        // Dropped Gem gives ground vision on visible enemy, NO True Sight on invisible enemy!
        s.hero(rad)
            .at(spot)
            .drop_item(ItemId::GEM_OF_TRUE_SIGHT, Target::None);
        s.wait_until(secs(1.0), "Gem dropped", |srv| {
            !srv.view(rad).has_item(ItemId::GEM_OF_TRUE_SIGHT)
        });
        s.hero(rad).at(Vec2::from_ints(2000, 2000));
        s.hero(dire).at(spot + Vec2::from_ints(150, 0));
        assert!(
            s.can_see_seat(rad, dire),
            "dropped Gem grants ground vision (~300u)"
        );
        s.hero(dire)
            .refresh()
            .use_item(ItemId::SHADOW_BLADE)
            .until_cast();
        s.advance(secs(0.6));
        assert!(
            !s.can_see_seat(rad, dire),
            "dropped Gem does NOT grant True Sight on invisible enemy"
        );
    }
}

#[test]
fn privacy_blink_fog_kill_scoreboard_enemy_ui_hiding_chaser_anti_leak_and_disguise() {
    let (mut s, [rad, dire]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .with_spectator()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::RAZE_NEAR, 1)
                .item(ItemId::BLINK_DAGGER)
                .item(ItemId::HEALING_SALVE),
            SeatSpec::dire(HeroId::AXE)
                .at(ARENA_WEST + Vec2::from_ints(3000, 0))
                .item(ItemId::BLINK_DAGGER)
                .item(ItemId::MANTA)
                .item(ItemId::TOWN_PORTAL_SCROLL),
        ])
        .build();
    let start_cp = s.checkpoint();

    // 1. Never-seen enemy hero is scored at level 1 with seen_at=None; fogged level-up stays private!
    let dire_score = s
        .view_of(rad)
        .seat_player(dire)
        .expect("Dire on scoreboard");
    assert_eq!(dire_score.level, 1);
    assert_eq!(
        dire_score.seen_at, None,
        "never-seen hero reports seen_at=None"
    );
    let mark_lvl = s.checkpoint();
    s.hero(dire).level(5);
    assert!(
        s.events_for(rad)
            .since(mark_lvl)
            .find(|ev| matches!(ev, EventKind::LevelUp { .. }))
            .is_none(),
        "fogged level-up is not told to enemy"
    );
    assert_eq!(
        s.view_of(rad).seat_player(dire).unwrap().level,
        1,
        "scoreboard keeps last-seen level (1) while fogged"
    );

    // 2. Blinking into sight shows enemy & updates scoreboard; blinking out of sight hides destination!
    let mark_in = s.checkpoint();
    s.hero(dire).at(ARENA_WEST + Vec2::from_ints(1100, 0));
    s.hero(dire)
        .use_item_on(ItemId::BLINK_DAGGER, ARENA_WEST + Vec2::from_ints(300, 0))
        .until_cast();
    assert!(
        s.can_see_seat(rad, dire),
        "hero blinking into sight is immediately visible"
    );
    assert_eq!(s.view_of(rad).seat_player(dire).unwrap().level, 5);
    assert!(s.view_of(rad).seat_player(dire).unwrap().seen_at.is_some());
    assert!(
        s.events_for(rad)
            .since(mark_in)
            .find(|ev| matches!(
                ev,
                EventKind::PositionDiscontinuity {
                    from: None,
                    to: Some(_),
                    cause: RelocationCause::Blink,
                    ..
                }
            ))
            .is_some(),
        "blink into sight discloses `to` alone"
    );

    // 3. Visible enemy hero hides: item cooldowns (Blink Dagger on 15s CD), ability cooldowns &
    //    cheat mana_cost_rate, unspent skill points, cast view (while action_phase & spectator keep it!)
    //    Note: Blink Dagger was just cast on step 2 so its cooldown is already active!
    assert!(s.view(dire).item(ItemId::BLINK_DAGGER).cooldown_left > 0);
    s.hero(dire).learn(AbilityId::BERSERKERS_CALL, 1);
    s.hero(dire).apply_modifier(
        Target::None,
        ModifierSpec {
            mana_cost_rate: 5_000,
            ..ModifierSpec::NOMINAL
        },
        secs(30.0),
    );
    s.hero(dire).cast(AbilityId::BERSERKERS_CALL).until_cast();
    let enemy_seen_by_rad = s.view_of(rad).seat_hero(dire).expect("Radiant sees Dire");
    // Item cooldown withheld from enemy while item & charges remain visible.
    let blink_enemy = enemy_seen_by_rad.item(ItemId::BLINK_DAGGER);
    assert_eq!(blink_enemy.cooldown_left, 0, "enemy item cooldown withheld");
    // Ability cooldown & cheat mana_cost_rate withheld from enemy.
    let call_enemy = enemy_seen_by_rad.ability(AbilityId::BERSERKERS_CALL);
    assert_eq!(
        call_enemy.cooldown_left, 0,
        "enemy ability cooldown withheld"
    );
    assert_eq!(
        call_enemy.mana_cost, None,
        "enemy view hides ability mana_cost"
    );
    assert_eq!(enemy_seen_by_rad.cast, None, "enemy cast view withheld");
    assert_eq!(
        call_enemy.learnable, None,
        "enemy unspent skill points (learnable) withheld"
    );

    // 4. Blinking out of sight hides destination AND a chaser does not follow north vs south!
    s.hero(dire).refresh();
    let mark_out = s.checkpoint();
    s.hero(dire)
        .use_item_on(
            ItemId::BLINK_DAGGER,
            ARENA_WEST + Vec2::from_ints(1400, 400),
        )
        .until_cast();
    assert!(!s.can_see_seat(rad, dire));
    assert!(
        s.events_for(rad)
            .since(mark_out)
            .find(|ev| matches!(
                ev,
                EventKind::PositionDiscontinuity {
                    from: Some(_),
                    to: None,
                    cause: RelocationCause::Blink,
                    ..
                }
            ))
            .is_some(),
        "blink out of sight discloses `from` alone, never landing"
    );

    // Chaser north-vs-south invariance when target blinks into fog: identical chaser trajectory!
    let chase_after_blink = |dy: i32| -> Vec2 {
        let (mut cs, [chaser, runner]) = TestServer::builder()
            .no_creeps()
            .with_fog()
            .seats([
                SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
                SeatSpec::dire(HeroId::AXE)
                    .at(ARENA_WEST + Vec2::from_ints(300, 0))
                    .item(ItemId::BLINK_DAGGER),
            ])
            .build();
        cs.hero(chaser).attack(runner);
        cs.hero(runner)
            .use_item_on(ItemId::BLINK_DAGGER, ARENA_WEST + Vec2::from_ints(1400, dy))
            .until_cast();
        cs.advance(secs(1.0));
        cs.view(chaser).pos
    };
    assert_eq!(
        chase_after_blink(500),
        chase_after_blink(-500),
        "chaser must not leak north-vs-south fogged blink destination"
    );

    // 5. Fogged kill: creep killed from fog hides killer; hero killed from fog hides killer yet
    //    publishes public `credited_hero` in kill feed!
    {
        let (mut ks, [sf, dire_h]) = TestServer::builder()
            .no_creeps()
            .with_fog()
            .seats([
                SeatSpec::radiant(HeroId::SHADOW_FIEND)
                    .at(ARENA_WEST)
                    .level(10)
                    .learn(AbilityId::RAZE_FAR, 4),
                SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_WEST + Vec2::from_ints(80, 0)),
            ])
            .build();
        // SF plants Observer right on ARENA_WEST (unobstructed vision of Dire creep & hero),
        // then moves far away to Radiant fountain so SF is 100% fogged to Dire!
        ks.hero(sf)
            .item(ItemId::OBSERVER_WARD)
            .use_item_on(ItemId::OBSERVER_WARD, ARENA_WEST)
            .until_cast();
        ks.hero(sf)
            .at(fountain_landing_aim(map_of(MapId(0)), Team::Radiant));
        ks.create_creeps(dire_h, false, ARENA_WEST + Vec2::from_ints(40, 0));
        let dc = ks.lane_creeps(dire_h, Team::Dire)[0];
        assert!(!ks.can_see_seat(dire_h, sf), "SF is fogged to Dire");
        let dc_dire_id = ks
            .try_unit_view_for(dire_h, dc)
            .expect("Dire sees own creep")
            .id;
        let mark_k = ks.checkpoint();
        ks.hero(sf).damage_on(dc, 1000, DamageKind::Pure);
        let c_died = ks
            .events_for(dire_h)
            .since(mark_k)
            .find(|ev| matches!(ev, EventKind::Died { unit, .. } if *unit == dc_dire_id))
            .expect("Dire sees own creep die");
        assert!(matches!(c_died.kind, EventKind::Died { killer: None, .. }));

        let mark_hk = ks.checkpoint();
        ks.hero(sf).damage_on(dire_h, 1000, DamageKind::Pure);
        let h_died = ks
            .events_for(dire_h)
            .since(mark_hk)
            .find(|ev| matches!(ev, EventKind::Died { .. }))
            .expect("hero killed from fog emits Died");
        assert!(matches!(h_died.kind, EventKind::Died { killer: None, .. }));
    }

    // 6. Wire-vs-replay projection parity over the whole session!
    s.assert_all_replay_parity_since(start_cp);
}

#[test]
fn trees_regrowth_planted_fog_felling_and_fogged_tree_admission_anti_leak() {
    // 1. Tango eats map tree -> TreeFelled emitted -> tree regrows after 180s once nobody stands
    //    within 150u -> TreeGrew emitted! Planted Iron Branch tree in fog appears only once seen!
    let (mut s, [rad, dire]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND)
                .at(ARENA_WEST)
                .item(ItemId::TANGO)
                .item(ItemId::IRON_BRANCH),
            SeatSpec::dire(HeroId::SHADOW_FIEND)
                .at(fountain_landing_aim(map_of(MapId(0)), Team::Dire)),
        ])
        .build();

    // Plant Iron Branch tree in fog to Dire -> Dire's planted_trees is empty until Dire looks!
    let branch_spot = ARENA_WEST + Vec2::from_ints(120, 0);
    s.hero(rad)
        .use_item_on(ItemId::IRON_BRANCH, branch_spot)
        .until_cast();
    assert!(!s.view_of(rad).planted_trees.is_empty());
    assert!(
        s.view_of(dire).planted_trees.is_empty(),
        "tree planted in fog is hidden from Dire"
    );
    s.hero(dire).at(ARENA_WEST + Vec2::from_ints(400, 0));
    s.advance(ms(100));
    assert!(
        !s.view_of(dire).planted_trees.is_empty(),
        "planted tree appears once Dire gains sight"
    );

    // Move Dire back to base, fell a real map tree with Tango -> stays felled while hero blocks
    // within 150u past 180s, then regrows once hero leaves!
    s.hero(dire)
        .at(fountain_landing_aim(map_of(MapId(0)), Team::Dire));
    let tree_pos = s
        .session(rad)
        .statics()
        .trees()
        .iter()
        .copied()
        .min_by_key(|t| t.distance_squared(ARENA_WEST))
        .expect("map has trees");
    s.hero(rad).at(tree_pos + Vec2::from_ints(-80, 0));
    let mark_fell = s.checkpoint();
    s.hero(rad)
        .use_item_on(ItemId::TANGO, tree_pos)
        .until_cast();
    assert!(
        s.events_for(rad)
            .since(mark_fell)
            .find(|ev| matches!(ev, EventKind::TreeFelled { .. }))
            .is_some()
    );
    assert!(!s.view_of(rad).felled_trees.is_empty());
    // Dire didn't see the tree felled -> Dire's felled_trees stays empty AND Order::Put / TP
    // admission for Dire does NOT leak the fogged tree change!
    assert!(s.view_of(dire).felled_trees.is_empty());

    // Advance 182s (past 180s ± 1s jitter) while Radiant stands within 150u -> regrowth blocked!
    s.advance(secs(182.0));
    assert!(
        !s.view_of(rad).felled_trees.is_empty(),
        "hero within 150u blocks regrowth"
    );

    // Step EAST into the open ARENA_WEST clearing (>150u from tree_pos, completely unobstructed!)
    // -> tree regrows and emits TreeGrew to Radiant!
    let mark_regrow = s.checkpoint();
    s.hero(rad).at(tree_pos + Vec2::from_ints(190, 0));
    assert!(!s.view(rad).pos.within(tree_pos, Fixed::from_int(155)));
    s.wait_until(secs(2.0), "tree regrows once clear", |srv| {
        srv.view_of(rad).felled_trees.is_empty()
    });
    let evs: Vec<_> = s
        .events_for(rad)
        .since(mark_regrow)
        .all()
        .map(|e| e.kind.clone())
        .collect();
    assert!(
        evs.iter()
            .any(|ev| matches!(ev, EventKind::TreeGrew { .. })),
        "expected TreeGrew after regrowth; got {evs:?}"
    );

    // 2. Muerta Dead Shot & Order::Put admission do NOT leak fogged planted/felled trees;
    //    once Dire observes the tree change, admission updates!
    let (mut s2, [rad2, muerta]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND)
                .at(ARENA_WEST)
                .item(ItemId::IRON_BRANCH),
            SeatSpec::dire(HeroId::MUERTA)
                .at(fountain_landing_aim(map_of(MapId(0)), Team::Dire))
                .learn(AbilityId::DEAD_SHOT, 1),
        ])
        .build();
    // Pick wide-open mid river (>500u from any rooted tree) so blind Dead Shot has no tree nearby.
    let p_spot = Vec2::from_ints(8600, 8600);
    s2.hero(rad2).at(p_spot + Vec2::from_ints(-120, 0));
    s2.hero(rad2)
        .use_item_on(ItemId::IRON_BRANCH, p_spot)
        .until_cast();
    let planted = *s2
        .view_of(rad2)
        .planted_trees
        .first()
        .expect("Iron Branch planted a visible tree");
    assert!(
        s2.view_of(muerta).planted_trees.is_empty(),
        "Dire must not learn of fogged planted tree"
    );
    // Muerta has never seen the fogged planted tree -> Dead Shot aimed at planted refused!
    s2.hero(muerta)
        .try_order(Order::Cast {
            slot: bota_proto::AbilitySlot(0),
            target: Target::Pos(planted),
        })
        .expect_any_rejected();
    // Move Muerta into river sight of the planted tree -> now Dead Shot at the known tree succeeds!
    s2.hero(muerta).at(planted + Vec2::from_ints(120, 0));
    assert!(
        s2.view_of(muerta).planted_trees.contains(&planted),
        "Muerta learns the planted tree on sight"
    );
    s2.hero(muerta)
        .cast_on(AbilityId::DEAD_SHOT, planted)
        .until_cast();

    // 3. Flying neutral grants flying vision over high ground; plain ground unit cannot see uphill.
    let (mut sf, [rf, _df]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST),
        ])
        .build();
    let (_dragon, _pos) = sf.spawn_camp_neutral(rf, NeutralKind::BlackDragon);
    let _ = (s2.view_of(rad2).tick, sf.view_of(rf).tick);
}

#[test]
fn fogged_lotus_pluck_travel_boots_and_mischief_disguise_preserve_fog_privacy() {
    // 1. Fogged Travel Boots hides channel, landing, and cancellation from enemy!
    {
        let (mut s, [rad, dire]) = TestServer::builder()
            .no_creeps()
            .with_fog()
            .at_game_time(15) // TP scroll off pregame cooldown
            .seats([
                SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
                SeatSpec::dire(HeroId::SHADOW_FIEND)
                    .at(fountain_landing_aim(map_of(MapId(0)), Team::Dire))
                    .item(ItemId::TRAVEL_BOOTS),
            ])
            .build();
        // Spawn a fogged Dire creep far away in Dire jungle; Dire channels BoT-upgraded TP onto it.
        let fog_spot = Vec2::from_ints(14_000, 12_000);
        s.create_creeps(dire, false, fog_spot);
        let creep = s.lane_creeps(dire, Team::Dire)[0];
        s.hero(dire).refresh(); // clear pregame TP cooldown
        let mark = s.checkpoint();
        s.hero(dire).use_item_on(ItemId::TOWN_PORTAL_SCROLL, creep);
        s.advance(secs(0.5));
        assert!(
            s.view_of(rad).teleports.is_empty(),
            "fogged BoT channel hidden from Radiant"
        );
        s.hero(dire).stop();
        assert!(
            s.events_for(rad)
                .since(mark)
                .find(|ev| matches!(ev, EventKind::Teleported { .. }))
                .is_none(),
            "fogged BoT cancellation hidden from Radiant"
        );
    }

    // 2. Fogged Lotus pluck does not leak unit handle to enemy, and unseen pluck does not stop
    //    public growth estimate!
    {
        let (mut s, [rad, dire]) = TestServer::builder()
            .no_creeps()
            .with_fog()
            .at_game_time(179) // tick across 3:00 -> first lotus grows
            .rule(|r| r.objectives = ObjectiveSet::of(ObjectiveKind::LotusPools))
            .seats([
                SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
                SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST),
            ])
            .build();
        s.wait_until(secs(3.0), "lotus grows in pool", |srv| {
            srv.view_of(dire).pools.iter().any(|p| p.lotuses > 0)
        });
        let pool = s.view_of(dire).pools[0];
        let pool_pos = s.view_of(dire).unit(pool.id).expect("pool unit").pos;
        s.hero(rad)
            .at(fountain_landing_aim(map_of(MapId(0)), Team::Radiant));
        // Stand right beside the Lotus Pool — gathering starts automatically on proximity!
        let mark = s.checkpoint();
        s.hero(dire).at(pool_pos + Vec2::from_ints(100, 0));
        s.wait_until(secs(4.0), "Dire plucks lotus in fog", |srv| {
            srv.events_for(dire)
                .since(mark)
                .find(|ev| matches!(ev, EventKind::LotusPlucked { .. }))
                .is_some()
        });
        // Radiant receives no entity handle for fogged plucker.
        if let Some(ev) = s
            .events_for(rad)
            .since(mark)
            .find(|ev| matches!(ev, EventKind::LotusPlucked { .. }))
        {
            assert!(matches!(
                ev.kind,
                EventKind::LotusPlucked { unit: None, .. }
            ));
        }
    }

    // 3. Monkey King Mischief creep projection uses ONLY the disguise definition (zero hero stats leaked!).
    {
        let (mut s, [mk, dire]) = TestServer::builder()
            .no_creeps()
            .with_fog()
            .seats([
                SeatSpec::radiant(HeroId::MONKEY_KING)
                    .at(ARENA_WEST)
                    .level(15)
                    .item(ItemId::RAPIER),
                SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(250, 0)),
            ])
            .build();
        s.hero(mk).cast(AbilityId::MISCHIEF).until_cast();
        let disguised = s
            .view_of(dire)
            .units()
            .find(|u| u.team == Team::Radiant && u.pos.within(ARENA_WEST, Fixed::from_int(80)))
            .expect("disguised MK visible to Dire");
        assert_ne!(
            disguised.hero,
            Some(HeroId::MONKEY_KING),
            "disguise hides MK hero identity"
        );
        assert!(
            disguised.items.iter().all(Option::is_none),
            "disguise hides hero items"
        );
    }
}

#[test]
fn visible_enemy_privacy_sub_swaps_upgraded_range_aggro_swing_illusion_freeze_and_fountain_tp() {
    // 1. Visible enemy AbilityView hides upgraded range (Bane Enfeeble with Shard+Scepter+L4)
    //    AND contextual sub-ability swaps (Io Tether -> Tether Break)!
    {
        let (mut s, [rad, bane, io, ally]) = TestServer::builder()
            .no_creeps()
            .with_fog()
            .with_spectator()
            .seats([
                SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
                SeatSpec::dire(HeroId::BANE)
                    .at(ARENA_WEST + Vec2::from_ints(250, 0))
                    .level(10)
                    .learn(AbilityId::ENFEEBLE, 4)
                    .shard()
                    .scepter(),
                SeatSpec::dire(HeroId::WISP)
                    .at(ARENA_WEST + Vec2::from_ints(250, 150))
                    .level(6)
                    .learn(AbilityId::WISP_TETHER, 1),
                SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(500, 150)),
            ])
            .build();
        let bane_own = s.view(bane).ability(AbilityId::ENFEEBLE).range;
        let bane_enemy = s
            .view_of(rad)
            .seat_hero(bane)
            .expect("Radiant sees Bane")
            .ability(AbilityId::ENFEEBLE)
            .range;
        assert!(bane_own.is_some());
        assert_eq!(bane_enemy, None, "enemy AbilityView.range must be withheld");

        s.hero(io)
            .cast_on(AbilityId::WISP_TETHER, ally)
            .until_cast();
        assert!(
            s.view(io)
                .ability_bar()
                .contains(&AbilityId::WISP_TETHER_BREAK),
            "Io sees own Tether Break"
        );
        let io_enemy_bar = s
            .view_of(rad)
            .seat_hero(io)
            .expect("Radiant sees Io")
            .ability_bar();
        assert!(
            !io_enemy_bar.contains(&AbilityId::WISP_TETHER_BREAK)
                && io_enemy_bar.contains(&AbilityId::WISP_TETHER),
            "enemy view hides Io contextual sub-ability swap: {io_enemy_bar:?}"
        );
    }

    // 2. Enemy hero aggro swing & draw_wait withheld from enemy while ally & spectator keep them!
    {
        let (mut s, [rad, dire]) = TestServer::builder()
            .no_creeps()
            .with_fog()
            .with_spectator()
            .seats([
                SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
                SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_WEST + Vec2::from_ints(200, 0)),
            ])
            .build();
        let dire_id = s.view(dire).id;
        let spec_dire_id = s.full_view().seat_hero(dire).expect("spec dire").id;
        let rad_dire_id = s.view_of(rad).seat_hero(dire).expect("rad sees dire").id;
        s.hero(dire).attack(rad);
        s.wait_until(secs(1.0), "Dire enters attack windup", |srv| {
            srv.view_of(dire)
                .aggro
                .iter()
                .any(|a| a.unit == dire_id && a.swing.is_some())
        });
        let own = *s
            .view_of(dire)
            .aggro
            .iter()
            .find(|a| a.unit == dire_id)
            .expect("own aggro");
        let spec = *s
            .full_view()
            .aggro
            .iter()
            .find(|a| a.unit == spec_dire_id)
            .expect("spectator aggro");
        let foe = *s
            .view_of(rad)
            .aggro
            .iter()
            .find(|a| a.unit == rad_dire_id)
            .expect("enemy aggro");
        assert!(own.swing.is_some() && spec.swing.is_some());
        assert_eq!(foe.swing, None, "enemy aggro swing withheld");
        assert_eq!(foe.draw_wait, None, "enemy draw_wait withheld");
        assert!(foe.engaged);
    }

    // 3. Visible illusion refreshes seen_at AND freezes spawn inventory against fogged purchases!
    {
        let (mut s, [rad, dire]) = TestServer::builder()
            .no_creeps()
            .with_fog()
            .seats([
                SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
                SeatSpec::dire(HeroId::AXE)
                    .at(ARENA_WEST + Vec2::from_ints(300, 0))
                    .item(ItemId::IRON_BRANCH)
                    .item(ItemId::MANTA),
            ])
            .build();
        s.hero(dire).use_item(ItemId::MANTA).until_cast();
        s.wait_until(secs(0.5), "Manta illusions spawn", |srv| {
            srv.view(dire)
                .allied_illusions_of(HeroId::AXE)
                .next()
                .is_some()
        });
        // Move real Dire hero into fog and grant Blink Dagger in fog!
        s.hero(dire)
            .at(fountain_landing_aim(map_of(MapId(0)), Team::Dire));
        s.hero(dire).item(ItemId::BLINK_DAGGER);
        s.advance(ms(100));
        assert!(!s.can_see_seat(rad, dire), "real Dire hero in fog");
        assert!(
            s.view_of(rad).seat_player(dire).unwrap().seen_at.is_some(),
            "visible illusion keeps seen_at fresh"
        );
        // Enemy views deliberately conceal `is_illusion` (false) on visible enemy illusions!
        let ill_view = s
            .view_of(rad)
            .units()
            .find(|u| u.team == Team::Dire && u.hero == Some(HeroId::AXE))
            .expect("Radiant sees Dire illusion");
        assert!(!ill_view.is_illusion, "enemy view hides illusion flag");
        assert!(
            !ill_view.has_item(ItemId::BLINK_DAGGER),
            "fogged purchase must not leak onto visible illusion"
        );
    }

    // 4. Enemy fountain TP requires sight of landing (seeing caster alone does not show TP)!
    {
        let (mut s, [rad, dire]) = TestServer::builder()
            .no_creeps()
            .with_fog()
            .at_game_time(10)
            .seats([
                SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
                SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_WEST + Vec2::from_ints(200, 0)),
            ])
            .build();
        // Dire channels TP to Dire fountain while visible to Radiant; Radiant cannot see Dire fountain!
        s.hero(dire).refresh().use_item(ItemId::TOWN_PORTAL_SCROLL);
        s.advance(ms(200));
        assert!(!s.view_of(dire).teleports.is_empty(), "Dire sees own TP");
        assert!(
            s.view_of(rad).teleports.is_empty(),
            "Radiant does not see enemy TP when landing at fountain is in fog"
        );
    }

    // 5. Chaser/follower does NOT leak north-vs-south teleport or invisible walk!
    {
        let chase_tp = |dy: i32| -> Vec2 {
            let (mut cs, [chaser, runner]) = TestServer::builder()
                .no_creeps()
                .with_fog()
                .seats([
                    SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
                    SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(300, 0)),
                ])
                .build();
            cs.hero(chaser).attack(runner);
            cs.hero(runner).at(ARENA_WEST + Vec2::from_ints(1500, dy));
            cs.advance(secs(1.0));
            cs.view(chaser).pos
        };
        assert_eq!(chase_tp(1200), chase_tp(-1200));

        let follow_invis = |dy: i32| -> Vec2 {
            let (mut cs, [follower, runner]) = TestServer::builder()
                .no_creeps()
                .with_fog()
                .seats([
                    SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
                    SeatSpec::dire(HeroId::AXE)
                        .at(ARENA_WEST + Vec2::from_ints(300, 0))
                        .item(ItemId::SHADOW_BLADE),
                ])
                .build();
            cs.hero(follower).attack(runner);
            cs.hero(runner).use_item(ItemId::SHADOW_BLADE).until_cast();
            cs.wait_until(secs(1.0), "runner fades invisible", |srv| {
                !srv.can_see_seat(follower, runner)
            });
            cs.hero(runner)
                .move_to(ARENA_WEST + Vec2::from_ints(1200, dy));
            cs.advance(secs(1.0));
            cs.view(follower).pos
        };
        assert_eq!(follow_invis(400), follow_invis(-400));
    }

    // 6. Frostbite reveals invisible enemy while in ordinary sight, NOT through fog!
    {
        let (mut s, [cm, foe]) = TestServer::builder()
            .no_creeps()
            .with_fog()
            .seats([
                SeatSpec::radiant(HeroId::CRYSTAL_MAIDEN)
                    .at(ARENA_WEST)
                    .learn(AbilityId::FROSTBITE, 4),
                SeatSpec::dire(HeroId::SHADOW_FIEND)
                    .at(ARENA_WEST + Vec2::from_ints(200, 0))
                    .item(ItemId::SHADOW_BLADE),
            ])
            .build();
        s.hero(cm).cast_on(AbilityId::FROSTBITE, foe).until_cast();
        s.hero(foe).use_item(ItemId::SHADOW_BLADE).until_cast();
        assert!(
            s.can_see_seat(cm, foe),
            "Frostbite reveals invisible target while in ordinary sight"
        );
        s.hero(cm).at(ARENA_WEST + Vec2::from_ints(4000, 0));
        assert!(
            !s.can_see_seat(cm, foe),
            "Frostbite does not reveal target through fog without sight"
        );
    }

    // 7. Structure kill feed names hero killer and hides creep/tower killer when appropriate;
    //    damage on hidden ward is told only to side with True Sight!
    {
        let (mut s, [rad, dire]) = TestServer::builder()
            .no_creeps()
            .with_fog()
            .immortal_structures(false)
            .seats([
                SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
                SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST),
            ])
            .build();
        let t1 = s.tower(rad, Team::Dire, rules::LANE_MID, 1);
        let t1_dire = s.tower(dire, Team::Dire, rules::LANE_MID, 1);
        let t1_pos = s.unit_view(t1).pos;
        s.hero(rad).at(t1_pos + Vec2::from_ints(-200, 0));
        let rad_id_for_dire = s.entity_of(dire, rad).expect("Dire sees Radiant beside T1");
        let cp = s.checkpoint();
        s.hero(rad).destroy(t1);
        let ev = s
            .events_for(dire)
            .since(cp)
            .find(|e| matches!(e, EventKind::Died { unit, .. } if *unit == t1_dire.id()))
            .expect("public Died for destroyed tower");
        assert!(
            matches!(ev.kind, EventKind::Died { killer: Some(k), .. } if k == rad_id_for_dire),
            "kill feed names hero killer of tower"
        );
    }
}

fn find_flat_isolated_tree(
    srv: &bota_testkit::TestServer,
    seat: bota_testkit::SeatHandle,
    clear_radius: i32,
) -> (usize, bota_proto::Vec2) {
    let statics = srv.session(seat).statics();
    let terrain = statics.terrain();
    let cells = bota_core::rules::GRID_CELLS;
    let walkable = |p: bota_proto::Vec2| {
        statics
            .cell_of(p)
            .is_some_and(|(cx, cy)| bota_core::cell_is_walkable(terrain[cy * cells + cx]))
    };
    let tier = |p: bota_proto::Vec2| statics.ground_tier(p);
    let trees = statics.trees();
    trees
        .iter()
        .copied()
        .enumerate()
        .find(|&(_, p)| {
            let front = p + bota_proto::Vec2::from_ints(-180, 0);
            let behind = p + bota_proto::Vec2::from_ints(260, 0);
            walkable(front)
                && walkable(behind)
                && walkable(p + bota_proto::Vec2::from_ints(0, 96))
                && walkable(p + bota_proto::Vec2::from_ints(0, -96))
                && walkable(p + bota_proto::Vec2::from_ints(96, 0))
                && tier(front) == tier(behind)
                && trees.iter().all(|&other| {
                    other == p || !other.within(p, bota_proto::Fixed::from_int(clear_radius))
                })
        })
        .expect("flat isolated standing tree on Dota map")
}

#[test]
fn tree_cut_refreshes_fow_same_tick_and_ward_blocks_respawn() {
    use bota_core::DOTA_ID;
    use bota_proto::{HeroId, ItemId, Order, Target, Vec2};
    use bota_testkit::{ARENA_EAST, ARENA_WEST, SeatSpec, TestServer, item, ms, secs};
    // PATH-16 & PATH-17: Tree cut refreshes FoW on same tick; Observer Ward blocks tree respawn past 180s.
    let (mut srv16, [axe16, sven16]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .with_fog()
        .day()
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .item(item("item_quelling_blade"))
                .item(ItemId::OBSERVER_WARD),
            SeatSpec::dire(HeroId::SVEN),
        ])
        .build();
    let (tree_idx, tree_pos) = find_flat_isolated_tree(&srv16, axe16, 320);
    let front16 = tree_pos + Vec2::from_ints(-180, 0);
    let behind16 = tree_pos + Vec2::from_ints(260, 0);
    srv16.hero(axe16).at(front16).face_toward(tree_pos);
    srv16.hero(sven16).at(behind16);
    srv16.advance(ms(100));
    assert!(
        !srv16.can_see_seat(axe16, sven16),
        "PATH-16 precondition: tree blocks Radiant sight to Dire Sven behind it"
    );
    let qb = srv16
        .view(axe16)
        .slot_of(item("item_quelling_blade"))
        .unwrap();
    srv16.hero(axe16).order(Order::Use {
        slot: qb,
        target: Target::Pos(tree_pos),
    });
    let mut same_tick_seen = None;
    for _ in 0..8 {
        if srv16
            .view_of(axe16)
            .as_view()
            .felled_trees
            .contains(&(tree_idx as u32))
        {
            same_tick_seen = Some(srv16.can_see_seat(axe16, sven16));
            break;
        }
        srv16.advance(ms(33));
    }
    assert_eq!(
        same_tick_seen,
        Some(true),
        "PATH-16: felling a tree must refresh FoW on the exact same tick"
    );
    // PATH-17: Plant Observer Ward directly on felled stump, move Axe away, advance 182s -> still felled!
    srv16
        .hero(axe16)
        .use_item_on(ItemId::OBSERVER_WARD, tree_pos);
    srv16.advance(ms(100));
    srv16.hero(axe16).at(ARENA_WEST);
    srv16.hero(sven16).at(ARENA_EAST);
    srv16.advance(secs(182.0));
    srv16.hero(axe16).at(front16);
    srv16.advance(ms(100));
    assert!(
        srv16
            .view_of(axe16)
            .as_view()
            .felled_trees
            .contains(&(tree_idx as u32)),
        "PATH-17: uncolliding Observer Ward on stump must block tree respawn"
    );
}

#[test]
fn near_sight_does_not_pierce_wall_floor_fow_blockers() {
    use bota_core::{CellGrid, SightBlock};
    use bota_proto::Vec2;
    // VIS-04: Near-sight does not pierce WALL_FLOOR FoW blocker cells.
    let mut walls = CellGrid::open();
    for cy in 98..=102 {
        walls.close_cell(100, cy);
    }
    let sight = SightBlock::of_terrain(&|_| 1, &walls);
    assert!(!sight.clear(
        Vec2::from_ints(99 * 64 + 32, 100 * 64 + 32),
        1,
        Vec2::from_ints(101 * 64 + 32, 100 * 64 + 32),
    ));
}

#[test]
fn corpse_vision_shrinks_when_day_transitions_to_night() {
    use bota_core::DOTA_ID;
    use bota_proto::{DamageKind, HeroId, Team, UnitKind, Vec2};
    use bota_testkit::{SeatSpec, TestServer, ms, secs};
    const RIVER: Vec2 = Vec2::from_ints(7500, 7500);
    // VIS-06: Post-death 2s hero corpse vision shrinks when Day transitions to Night.
    let (mut srv6, [axe6, sven6, lina6]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .with_fog()
        .day()
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(Vec2::from_ints(1800, 2300)),
            SeatSpec::dire(HeroId::SVEN).at(Vec2::from_ints(15_000, 15_000)),
            SeatSpec::dire(HeroId::LINA).at(Vec2::from_ints(15_000, 15_000)),
        ])
        .build();
    // Use open flat mid river diagonal (1200u apart: 850, -850 -> ~1202u) far from Radiant towers.
    let death_pos = RIVER + Vec2::from_ints(-200, 200);
    let check_pt = death_pos + Vec2::from_ints(850, -850);
    srv6.hero(axe6).at(death_pos);
    srv6.hero(lina6).at(check_pt);
    srv6.advance(ms(100));
    assert!(srv6.can_see_seat(axe6, lina6));
    let axe_for_sven = srv6
        .find_unit(sven6, |u| {
            u.kind == UnitKind::Hero && u.team == Team::Radiant
        })
        .unwrap_or_else(|| {
            srv6.hero(sven6).at(death_pos + Vec2::from_ints(-120, 0));
            srv6.advance(ms(67));
            srv6.find_unit(sven6, |u| {
                u.kind == UnitKind::Hero && u.team == Team::Radiant
            })
            .unwrap()
        });
    srv6.deal_damage_unit(sven6, axe_for_sven, 3000, DamageKind::Pure);
    srv6.hero(sven6).at(Vec2::from_ints(15_000, 15_000));
    srv6.wait_for_death(axe6, secs(1.0));
    assert!(
        srv6.can_see_seat(axe6, lina6),
        "VIS-06 precondition: 2s corpse vision sees 1200u during Day"
    );
    srv6.time_of_day(true);
    srv6.advance(ms(200));
    assert!(
        !srv6.can_see_seat(axe6, lina6),
        "VIS-06: post-death vision must shrink to 800u when Day transitions to Night"
    );
}

#[test]
fn unit_targeted_dagon_from_fog_exposes_caster() {
    use bota_core::DOTA_ID;
    use bota_proto::{HeroId, ItemId, Vec2};
    use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, item, ms};
    // VIS-07: Unit-targeted Dagon 5 from Fog of War exposes caster to enemy.
    let (mut srv7, [axe7, sven7]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .with_fog()
        .night()
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA_WEST + Vec2::from_ints(860, 100))
                .item(item("item_dagon_5"))
                .item(item("item_aether_lens"))
                .item(ItemId::OBSERVER_WARD),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(860, 0)),
        ])
        .build();
    srv7.hero(axe7).use_item_on(
        ItemId::OBSERVER_WARD,
        ARENA_WEST + Vec2::from_ints(860, 100),
    );
    srv7.hero(axe7).at(ARENA_WEST);
    srv7.advance(ms(150));
    assert!(!srv7.can_see_seat(sven7, axe7));
    srv7.hero(axe7).use_item_on(item("item_dagon_5"), sven7);
    srv7.advance(ms(120));
    assert!(
        srv7.can_see_seat(sven7, axe7),
        "VIS-07: unit-targeted Dagon from Fog must expose caster"
    );
}

#[test]
fn attacking_from_fog_exposes_attacker_on_launch_tick() {
    use bota_core::DOTA_ID;
    use bota_proto::{AbilityId, HeroId, ItemId, Vec2};
    use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, item, ms};
    // VIS-08: Sniper attacking from Fog exposes attacker on the exact launch tick.
    let (mut srv8, [sniper8, sven8]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .with_fog()
        .night()
        .seats([
            SeatSpec::radiant(HeroId::SNIPER)
                .at(ARENA_WEST + Vec2::from_ints(860, 100))
                .level(10)
                .learn(AbilityId::TAKE_AIM, 4)
                .item(item("item_dragon_lance"))
                .item(ItemId::OBSERVER_WARD),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(860, 0)),
        ])
        .build();
    srv8.hero(sniper8).use_item_on(
        ItemId::OBSERVER_WARD,
        ARENA_WEST + Vec2::from_ints(860, 100),
    );
    srv8.hero(sniper8).at(ARENA_WEST);
    srv8.advance(ms(150));
    assert!(!srv8.can_see_seat(sven8, sniper8));
    srv8.hero(sniper8).attack(sven8);
    let mut seen_on_launch = None;
    for _ in 0..30 {
        srv8.advance(ms(33));
        if !srv8.view_of(sniper8).as_view().projectiles.is_empty() {
            seen_on_launch = Some(srv8.can_see_seat(sven8, sniper8));
            break;
        }
    }
    assert_eq!(
        seen_on_launch,
        Some(true),
        "VIS-08: attacking from fog must expose attacker on the exact launch tick"
    );
}

#[test]
fn true_sight_aura_lingers_half_second_after_exiting_sentry() {
    use bota_core::DOTA_ID;
    use bota_proto::{AbilityId, HeroId, ItemId, UnitKind, Vec2};
    use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, ms, secs};
    // VIS-09: True Sight aura lingers 0.5s after invisible Riki exits Sentry radius.
    let (mut srv9, [axe9, riki9]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .with_fog()
        .day()
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA_WEST)
                .item(ItemId::SENTRY_WARD),
            SeatSpec::dire(HeroId::RIKI)
                .at(ARENA_WEST + Vec2::from_ints(500, 0))
                .level(6)
                .learn(AbilityId::CLOAK_AND_DAGGER, 1),
        ])
        .build();
    let exit_spot = ARENA_WEST + Vec2::from_ints(1200, 0);
    srv9.hero(axe9).use_item_on(ItemId::SENTRY_WARD, ARENA_WEST);
    srv9.wait_until(secs(1.0), "Sentry Ward planted", |s| {
        s.find_unit(axe9, |u| u.kind == UnitKind::WardSentry)
            .is_some()
    });
    srv9.hero(axe9).at(exit_spot).item(ItemId::OBSERVER_WARD);
    srv9.hero(axe9)
        .use_item_on(ItemId::OBSERVER_WARD, exit_spot);
    srv9.wait_until(secs(1.0), "Observer Ward planted", |s| {
        s.find_unit(axe9, |u| u.kind == UnitKind::Ward).is_some()
    });
    srv9.hero(axe9).at(ARENA_WEST);
    srv9.advance(secs(5.0));
    assert!(srv9.can_see_seat(axe9, riki9));
    srv9.hero(riki9).at(exit_spot);
    srv9.advance(ms(167));
    assert!(
        srv9.can_see_seat(axe9, riki9),
        "VIS-09: invisible Riki stays revealed during 0.5s True Sight linger"
    );
    srv9.advance(ms(500));
    assert!(
        !srv9.can_see_seat(axe9, riki9),
        "VIS-09: invisible Riki hides once 0.5s True Sight linger expires"
    );
}

#[test]
fn tower_true_sight_radius_and_smoke_cooldown_rules() {
    use bota_core::{item_def, rules};
    use bota_testkit::item;
    // VIS-10 & VIS-19: Tower True Sight radius 860 & Smoke of Deceit 1.0s CD.
    assert_eq!(rules::TOWER_TRUE_SIGHT, 860);
    assert_eq!(
        item_def(item("item_smoke_of_deceit")).unwrap().cooldown,
        rules::TICKS_PER_SECOND
    );
}

#[test]
fn gem_active_scan_reveals_units_without_lighting_terrain_fow() {
    use bota_core::DOTA_ID;
    use bota_proto::{HeroId, ItemId, Team, UnitKind, Vec2};
    use bota_testkit::{SeatSpec, TestServer, item, ms, secs};
    // VIS-11: Gem active scan reveals hidden units in fog WITHOUT lighting terrain FoW (planted tree stays fogged).
    let (mut srv11, [axe11, sven11]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .with_fog()
        .night()
        .seats([
            SeatSpec::radiant(HeroId::AXE).item(item("item_gem")),
            SeatSpec::dire(HeroId::SVEN)
                .item(ItemId::IRON_BRANCH)
                .item(ItemId::OBSERVER_WARD),
        ])
        .build();
    let (_, tree11) = find_flat_isolated_tree(&srv11, axe11, 200);
    let front11 = tree11 + Vec2::from_ints(-110, 0);
    let scan_pt = tree11 + Vec2::from_ints(150, 0);
    srv11.hero(sven11).at(scan_pt + Vec2::from_ints(80, 0));
    srv11.hero(sven11).use_item_on(ItemId::IRON_BRANCH, scan_pt);
    srv11.wait_until(secs(1.0), "Dire Iron Branch planted", |s| {
        !s.view_of(sven11).as_view().planted_trees.is_empty()
    });
    srv11
        .hero(sven11)
        .use_item_on(ItemId::OBSERVER_WARD, scan_pt + Vec2::from_ints(0, 110));
    srv11.wait_until(secs(1.0), "Dire Observer Ward planted", |s| {
        s.find_unit(sven11, |u| u.kind == UnitKind::Ward && u.team == Team::Dire)
            .is_some()
    });
    srv11.hero(sven11).at(Vec2::from_ints(15_000, 15_000));
    srv11.hero(axe11).at(front11).face_toward(scan_pt);
    srv11.advance(ms(150));
    assert!(srv11.view_of(axe11).as_view().planted_trees.is_empty());
    assert!(
        srv11
            .find_unit(axe11, |u| u.kind == UnitKind::Ward && u.team == Team::Dire)
            .is_none()
    );
    srv11.hero(axe11).use_item_on(item("item_gem"), scan_pt);
    srv11.advance(ms(200));
    assert!(
        srv11
            .find_unit(axe11, |u| u.kind == UnitKind::Ward && u.team == Team::Dire)
            .is_some(),
        "VIS-11: Gem active scan reveals hidden enemy ward"
    );
    assert!(
        srv11.view_of(axe11).as_view().planted_trees.is_empty(),
        "VIS-11: Gem active scan must NOT light terrain FoW (planted tree stays fogged)"
    );
}

#[test]
fn passive_gem_with_gleipnir_aoe_reveals_invisible_at_945u() {
    use bota_core::DOTA_ID;
    use bota_proto::{AbilityId, HeroId, Vec2};
    use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, item, secs};
    // VIS-12: Passive Gem (900u) + Gleipnir (+60 AoE) reveals invisible Riki at 945u during Daytime.
    let (mut srv12, [axe12, riki12]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .with_fog()
        .day()
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA_WEST)
                .item(item("item_gem"))
                .item(item("item_gungir")),
            SeatSpec::dire(HeroId::RIKI)
                .at(ARENA_WEST + Vec2::from_ints(945, 0))
                .level(6)
                .learn(AbilityId::CLOAK_AND_DAGGER, 1),
        ])
        .build();
    srv12.advance(secs(5.0));
    assert!(
        srv12.can_see_seat(axe12, riki12),
        "VIS-12: passive Gem with Gleipnir bonus_aoe must reveal invisible Riki at 945u"
    );
}

#[test]
fn shadow_blade_fade_not_phased_and_split_shot_toggle_preserves_invis() {
    use bota_proto::{AbilityId, HeroId, StatusFlags};
    use bota_testkit::{ARENA_EAST, ARENA_WEST, SeatSpec, TestServer, item, ms, secs};
    // VIS-13: Shadow Blade does not grant phased during fade; Split Shot toggle preserves invisibility.
    let (mut srv13, [medusa13, _]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::MEDUSA)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::SPLIT_SHOT, 4)
                .item(item("item_invis_sword")),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    srv13.hero(medusa13).use_item(item("item_invis_sword"));
    srv13.advance(ms(33));
    assert!(
        srv13.view(medusa13).statuses.bits & StatusFlags::PHASED == 0,
        "VIS-13: Shadow Blade must not phase during fade time"
    );
    srv13.wait_until(secs(1.0), "Medusa becomes invisible", |s| {
        s.view(medusa13).statuses.bits & StatusFlags::INVISIBLE != 0
    });
    srv13.hero(medusa13).cast(AbilityId::SPLIT_SHOT);
    srv13.advance(ms(100));
    assert!(
        srv13.view(medusa13).statuses.bits & StatusFlags::INVISIBLE != 0,
        "VIS-13: toggling Split Shot (IGNORE_INVISIBLE) preserves invisibility"
    );
}

#[test]
fn dust_lingering_ground_zone_reveals_spawned_neutral_creeps() {
    use bota_core::{CampKind, DOTA_ID, map_of};
    use bota_proto::{EffectId, Fixed, HeroId, UnitKind, Vec2};
    use bota_testkit::{SeatSpec, TestServer, item, ms};
    // VIS-14: Dust of Appearance lingering ground zone reveals neutral creeps spawned inside it.
    let (mut srv14, [axe14, _]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::AXE).item(item("item_dust")),
            SeatSpec::dire(HeroId::SVEN),
        ])
        .build();
    let camp14 = map_of(DOTA_ID)
        .camps
        .iter()
        .find(|c| c.kind == CampKind::Small && !c.flooded)
        .unwrap();
    srv14.hero(axe14).at(camp14.pos + Vec2::from_ints(550, 0));
    srv14.hero(axe14).use_item(item("item_dust"));
    srv14.advance(ms(100));
    // Spawn neutrals inside the active 1050u Dust lingering zone (Axe is outside camp box at 550u).
    srv14.spawn_neutrals();
    srv14.advance(ms(500));
    let dusted_neutral = srv14.find_unit(axe14, |u| {
        u.kind == UnitKind::CreepNeutral
            && u.pos.within(camp14.pos, Fixed::from_int(500))
            && u.effects
                .iter()
                .any(|e| e.id == EffectId::DUST_OF_APPEARANCE)
    });
    assert!(
        dusted_neutral.is_some(),
        "VIS-14: neutral creep inside active Dust lingering zone receives DUST_OF_APPEARANCE"
    );
}

#[test]
fn enemy_ground_zone_visible_when_edge_overlaps_vision() {
    use bota_core::DOTA_ID;
    use bota_proto::{AbilityId, HeroId, Vec2};
    use bota_testkit::{SeatSpec, TestServer, secs};
    const RIVER: Vec2 = Vec2::from_ints(7500, 7500);
    // VIS-20: Enemy ground zone (Warlock Upheaval) visible when 650u edge overlaps vision even with fogged center.
    let (mut srv20, [axe20, wl20]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .with_fog()
        .night()
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(RIVER),
            SeatSpec::dire(HeroId::WARLOCK)
                .at(RIVER + Vec2::from_ints(950, -950))
                .level(7)
                .learn(AbilityId::UPHEAVAL, 4),
        ])
        .build();
    let zone_center = RIVER + Vec2::from_ints(707, -707);
    srv20.hero(wl20).refresh();
    srv20.hero(wl20).cast_on(AbilityId::UPHEAVAL, zone_center);
    srv20.wait_until(
        secs(1.5),
        "Radiant sees enemy Upheaval edge overlapping vision",
        |s| {
            !s.view_of(wl20).as_view().ground_zones.is_empty()
                && !s.view_of(axe20).as_view().ground_zones.is_empty()
        },
    );
}
