//! Puck (`npc_dota_hero_puck`) black-box causal E2E tests.

use bota_proto::{
    AbilityId as Ab, ControlKind, DamageKind, EffectId as Ef, Fixed, HeroId, Inflictor,
    ModifierSpec, StatusFlags, Team, Vec2,
};
use bota_testkit::{ARENA_WEST, ScenarioBuilder, SeatSpec, assert_duration_approx, ms, secs};

const FOE_250: Vec2 = Vec2::from_ints(8250, 5000);
const FOE_300: Vec2 = Vec2::from_ints(8300, 5000);
const FOE_350: Vec2 = Vec2::from_ints(8350, 5000);
const FOE_400: Vec2 = Vec2::from_ints(8400, 5000);
const FOE_500: Vec2 = Vec2::from_ints(8500, 5000);

#[test]
fn puck_spawn_stats_and_puckish_disjoint_heals_hp_and_mana() {
    let (mut s, [puck, dk]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::PUCK).at(ARENA_WEST),
            SeatSpec::dire(HeroId::SVEN)
                .at(FOE_500)
                .level(7)
                .learn(Ab::STORM_BOLT, 4),
        ])
        .build();
    let st = s.view(puck);
    assert_eq!(st.attributes.strength, Fixed::from_int(17));
    assert_eq!(st.attributes.agility, Fixed::from_int(16));
    assert_eq!(st.attributes.intelligence, Fixed::from_int(23));
    assert_eq!(st.move_speed, Fixed::from_int(290));
    assert_eq!(st.attack_range, Fixed::from_int(550));

    // Disjointing an enemy hero spell projectile (Storm Bolt) with Phase Shift restores 9% HP & Mana.
    s.hero(puck)
        .level(15)
        .learn(Ab::PHASE_SHIFT, 4)
        .set_pools(25, 25);
    let max_hp = s.view(puck).max_hp;
    let mp0 = s.view(puck).mana;
    let mark = s.checkpoint();
    s.hero(dk).cast_on(Ab::STORM_BOLT, puck).until_launched();
    s.hero(puck).cast(Ab::PHASE_SHIFT).until_cast();
    s.advance(ms(200));
    let healed = s.healed_on_by(puck, puck, Inflictor::Ability(Ab::PUCKISH), mark);
    assert_eq!(
        healed,
        max_hp * 9 / 100,
        "Puckish restores 9% max HP on spell disjoint"
    );
    assert!(
        s.view(puck).mana > mp0 + 20,
        "Puckish restores Mana on spell disjoint"
    );

    // Disjointing a tower attack projectile does NOT trigger Puckish heal.
    let tower = s.tower(puck, Team::Dire, 1, 1);
    let t_pos = s.unit_view(tower).pos;
    s.hero(puck)
        .at(t_pos + Vec2::from_ints(-450, 0))
        .refresh()
        .set_pools(40, 100);
    s.wait_until(secs(2.0), "Dire tower launches projectile at Puck", |s| {
        s.view_of(puck)
            .projectiles
            .iter()
            .any(|p| p.source == Some(tower.id()))
    });
    let m_tow = s.checkpoint();
    s.hero(puck).cast(Ab::PHASE_SHIFT).until_cast();
    s.advance(ms(150));
    assert_eq!(
        s.healed_on_by(puck, puck, Inflictor::Ability(Ab::PUCKISH), m_tow),
        0,
        "Tower projectile disjoint must NOT trigger Puckish"
    );
}

#[test]
fn illusory_orb_vector_bend_alt_cast_straight_root_lock_and_ethereal_jaunt() {
    let (mut s, [puck, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::PUCK)
                .at(ARENA_WEST)
                .level(10)
                .learn(Ab::ILLUSORY_ORB, 4)
                .talent("special_bonus_unique_puck_orb_damage"),
            SeatSpec::dire(HeroId::PUDGE).at(FOE_350),
        ])
        .build();
    s.hero(foe).control(foe, ControlKind::Disarm, secs(15.0));

    // Vector-cast Illusory Orb bends, deals impact + pulse damage; Root blocks Ethereal Jaunt;
    // once Root ends, Jaunt teleports Puck to the orb.
    let aim = ARENA_WEST + Vec2::from_ints(800, 0);
    let m = s.checkpoint();
    s.hero(puck)
        .cast_vector(Ab::ILLUSORY_ORB, aim, aim + Vec2::from_ints(0, 200))
        .until_cast();
    s.advance(secs(0.6));
    assert!(
        s.events_for(puck)
            .since(m)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::ILLUSORY_ORB))
            .count()
            >= 2,
        "Illusory Orb must deal impact damage plus periodic pulse"
    );

    // Rooted Puck cannot cast Ethereal Jaunt.
    s.hero(foe).control(puck, ControlKind::Root, secs(0.4));
    s.hero(puck)
        .try_cast(Ab::ETHEREAL_JAUNT)
        .expect_any_rejected();
    assert_eq!(s.view(puck).pos, ARENA_WEST);

    // Once Root expires, Jaunt teleports Puck onto the curved orb (y > ARENA_WEST.y).
    s.wait_for_status_end(puck, StatusFlags::ROOTED, secs(1.0));
    s.hero(puck).cast(Ab::ETHEREAL_JAUNT).until_cast();
    assert!(
        s.view(puck).pos.x > ARENA_WEST.x + Fixed::from_int(300)
            && s.view(puck).pos.y > ARENA_WEST.y,
        "Vector Illusory Orb bent north and Jaunt moved Puck to orb ({:?})",
        s.view(puck).pos
    );

    // Alt-cast (toggle_auto) Illusory Orb flies straight (y unchanged on Jaunt).
    s.hero(puck)
        .at(ARENA_WEST)
        .refresh()
        .toggle_auto(Ab::ILLUSORY_ORB);
    s.hero(puck)
        .cast_vector(Ab::ILLUSORY_ORB, aim, aim + Vec2::from_ints(0, 200))
        .until_cast();
    s.advance(secs(0.6));
    s.hero(puck).cast(Ab::ETHEREAL_JAUNT).until_cast();
    assert_eq!(
        s.view(puck).pos.y,
        ARENA_WEST.y,
        "Alt-cast orb flies straight"
    );
}

#[test]
fn waning_rift_blink_damage_silence_bkb_and_talents() {
    let (mut s, [puck, foe, immune]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::PUCK)
                .at(ARENA_WEST)
                .level(25)
                .learn(Ab::WANING_RIFT, 4)
                .talent("special_bonus_unique_puck_7")
                .talent("special_bonus_unique_puck_6")
                .talent("special_bonus_unique_puck_2")
                .talent("special_bonus_unique_puck_rift_radius"),
            SeatSpec::dire(HeroId::PUDGE).at(FOE_500),
            SeatSpec::dire(HeroId::SVEN)
                .at(Vec2::from_ints(8500, 5180))
                .item("item_black_king_bar"),
        ])
        .build();
    s.hero(immune).use_item("item_black_king_bar").until_cast();

    let m = s.checkpoint();
    s.hero(puck).cast_on(Ab::WANING_RIFT, FOE_500).until_cast();
    assert_duration_approx(
        s.view(puck).ability_cooldown_remaining(Ab::WANING_RIFT),
        secs(10.0),
        ms(150),
        "L20R Waning Rift CD (12s -> 10s)",
    );
    assert!(
        s.view(puck).dist_to(FOE_500) <= 80.0,
        "L25L Waning Rift blinks 500u"
    );
    assert!(s.view(foe).is_silenced());
    let dmg = s
        .events_for(puck)
        .since(m)
        .damaged(foe)
        .by(Inflictor::Ability(Ab::WANING_RIFT))
        .total();
    assert!(
        dmg >= 210,
        "Waning Rift + L15L +60 dmg deals ~219 after 27% MR, got {dmg}"
    );
    // BKB enemy takes Magical damage, stores silence debuff, is NOT silenced.
    s.events_for(puck)
        .since(m)
        .damaged(immune)
        .by(Inflictor::Ability(Ab::WANING_RIFT))
        .assert_any();
    assert!(s.view(immune).has_effect(Ef::SILENCED));
    assert!(
        !s.view(immune).is_silenced(),
        "BKB suppresses Waning Rift silence"
    );
}

#[test]
fn phase_shift_banish_cancel_and_shard_instant_and_attack_bonus() {
    let (mut s, [puck, foe, far]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::PUCK)
                .at(ARENA_WEST)
                .level(7)
                .learn(Ab::PHASE_SHIFT, 4)
                .shard(),
            SeatSpec::dire(HeroId::PUDGE).at(FOE_400),
            SeatSpec::dire(HeroId::SVEN).at(Vec2::from_ints(8800, 5000)),
        ])
        .build();
    s.hero(foe).control(foe, ControlKind::Disarm, secs(15.0));

    let m = s.checkpoint();
    s.hero(puck).cast(Ab::PHASE_SHIFT).until_cast();
    s.advance(ms(150));
    assert!(s.view(puck).has_effect(Ef::PHASE_SHIFT));
    assert!(s.view(puck).is_out_of_game());
    assert!(!s.view(puck).is_phased());
    // Shard attacks nearby foe (within attack range) with +20 Magical bonus, ignores out-of-range Sven.
    s.events_for(puck)
        .since(m)
        .damaged(foe)
        .by(Inflictor::Ability(Ab::PHASE_SHIFT))
        .assert_any();
    s.events_for(puck).since(m).damaged(far).assert_none();

    // Rank 4 stays channeling past 1.0s, then Move cancels the channel.
    s.advance(secs(1.1));
    assert!(s.view(puck).is_channeling());
    let _ = s.hero(puck).move_to(ARENA_WEST + Vec2::from_ints(100, 0));
    s.wait_for_effect_end(puck, Ef::PHASE_SHIFT, secs(0.5));
    assert!(!s.view(puck).is_out_of_game());

    // Normal attack also carries Shard Magical bonus damage.
    let m_atk = s.checkpoint();
    s.hero(puck).attack(foe).until_hit();
    s.events_for(puck)
        .since(m_atk)
        .damaged(foe)
        .by(Inflictor::Ability(Ab::PHASE_SHIFT))
        .kind(DamageKind::Magical)
        .assert_any();
}

#[test]
fn dream_coil_leash_break_scepter_rapid_fire_through_disarm_stun_status_resist_and_reset() {
    let (mut s, [puck, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::PUCK)
                .at(ARENA_WEST)
                .level(25)
                .learn(Ab::DREAM_COIL, 3)
                .talent("special_bonus_unique_puck_coil_damage")
                .talent("special_bonus_unique_puck")
                .scepter(),
            SeatSpec::dire(HeroId::PUDGE).at(FOE_300).level(25),
        ])
        .build();
    s.hero(puck).control(puck, ControlKind::Disarm, secs(15.0));
    s.hero(foe).control(foe, ControlKind::Disarm, secs(15.0));

    // L25R reduces Dream Coil CD from 70s to 40s; no initial stun; Scepter fires even while Puck disarmed/stunned.
    let m0 = s.checkpoint();
    s.hero(puck).cast_on(Ab::DREAM_COIL, FOE_300).until_cast();
    assert_duration_approx(
        s.view(puck).ability_cooldown_remaining(Ab::DREAM_COIL),
        secs(40.0),
        ms(150),
        "L25R Dream Coil CD (70s -> 40s)",
    );
    assert!(s.view(foe).has_effect(Ef::DREAM_COIL));
    assert!(s.view(foe).is_leashed());
    assert!(!s.view(foe).is_stunned(), "Dream Coil has no initial stun");
    s.events_for(puck)
        .since(m0)
        .damaged(foe)
        .by(Inflictor::Ability(Ab::DREAM_COIL))
        .assert_any();

    // Scepter rapid fire continues attacking while Puck is disarmed AND while Puck is stunned!
    s.hero(foe).stun(puck, secs(2.0));
    let m_scep = s.checkpoint();
    s.advance(secs(1.5));
    s.events_for(puck)
        .since(m_scep)
        .damaged(foe)
        .by_attack()
        .assert_any();

    // Breaking coil (>600u) triggers break damage + stun; rapid fire continues through break stun.
    let m_brk = s.checkpoint();
    s.hero(foe).at(FOE_300 + Vec2::from_ints(700, 0));
    s.wait_for_effect(foe, Ef::DREAM_COIL_BREAK_STUN, secs(0.5));
    assert!(!s.view(foe).has_effect(Ef::DREAM_COIL));
    s.events_for(puck)
        .since(m_brk)
        .damaged(foe)
        .by(Inflictor::Ability(Ab::DREAM_COIL))
        .assert_any();

    // Status resistance (50%) halves Dream Coil leash duration (5s -> 2.5s at L1); ResetHero cleans up coil.
    let (mut s2, [puck2, foe2]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::PUCK)
                .at(ARENA_WEST)
                .level(6)
                .learn(Ab::DREAM_COIL, 1),
            SeatSpec::dire(HeroId::PUDGE).at(FOE_250),
        ])
        .build();
    s2.hero(foe2).apply_modifier(
        foe2,
        ModifierSpec {
            status_resist: 5000,
            ..ModifierSpec::NOMINAL
        },
        secs(10.0),
    );
    s2.hero(puck2).cast_on(Ab::DREAM_COIL, FOE_250).until_cast();
    let rem = s2.view(foe2).effect_remaining(Ef::DREAM_COIL).unwrap();
    assert_duration_approx(
        rem,
        secs(2.5),
        ms(150),
        "50% status resist halves L1 Dream Coil",
    );
    s2.hero(puck2).reset_hero();
    assert!(!s2.view(foe2).is_leashed());
}

#[test]
fn illusory_orb_pulses_around_its_current_position() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::TalentSlot;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let damage_at = |distance: i32| {
        let (mut s, [puck, sven]) = TestServer::builder()
            .arena_defaults()
            .seats([
                SeatSpec::radiant(HeroId::PUCK)
                    .at(ARENA_WEST)
                    .level(10)
                    .learn(AbilityId::ILLUSORY_ORB, 4)
                    .talent(TalentSlot(1)),
                SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(distance, 0)),
            ])
            .build();
        let mark = s.checkpoint();
        s.hero(puck)
            .cast_on(
                AbilityId::ILLUSORY_ORB,
                ARENA_WEST + Vec2::from_ints(700, 0),
            )
            .until_cast_within(secs(1.0));
        s.advance(secs(2.2));
        s.events_for(puck)
            .since(mark)
            .damaged(sven)
            .by_ability(AbilityId::ILLUSORY_ORB)
            .amounts()
    };
    assert_eq!(damage_at(115), vec![230]);
    assert_eq!(damage_at(350), vec![230, 7]);
}

#[test]
fn puck_dream_coil_does_not_apply_removed_initial_stun() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::StatusFlags;
    use bota_testkit::ARENA_EAST;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [puck, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::PUCK)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities(),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
        ])
        .build();
    s.hold_and_disarm_all(&[puck, axe], secs(15.0));

    let axe_pos = s.view(axe).pos;
    s.hero(puck)
        .cast_on(AbilityId::DREAM_COIL, axe_pos)
        .until_cast();
    s.wait_for_effect(axe, EffectId::DREAM_COIL, secs(0.5));
    assert!(!s.view(axe).is_stunned());
    assert!(s.view(axe).has_status(StatusFlags::LEASHED));
}

#[test]
fn puck_curved_illusory_orb_persists_past_linear_travel_time() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::Order;
    use bota_proto::Target;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [puck, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::PUCK)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities(),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(2000, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[puck, axe], secs(15.0));

    let start = ARENA_WEST + Vec2::from_ints(900, 0);
    let end = start + Vec2::from_ints(0, 400);
    let slot = s.view(puck).ability_slot(AbilityId::ILLUSORY_ORB);
    s.hero(puck).order(Order::Cast {
        slot,
        target: Target::Vector { start, end },
    });
    s.wait_until(secs(0.5), "curved Illusory Orb in flight", |s| {
        s.view_of(puck)
            .projectiles
            .iter()
            .any(|p| p.inflictor == Some(Inflictor::Ability(AbilityId::ILLUSORY_ORB)))
    });
    let launch_time = s.game_time();
    let mut max_dy = 0i32;
    let mut last_seen = launch_time;
    for _ in 0..56 {
        s.advance(ms(100));
        if let Some(orb) = s
            .view_of(puck)
            .projectiles
            .iter()
            .find(|p| p.inflictor == Some(Inflictor::Ability(AbilityId::ILLUSORY_ORB)))
        {
            last_seen = s.game_time();
            max_dy = max_dy.max((orb.pos.y - ARENA_WEST.y).to_int());
        }
    }
    let flight = last_seen - launch_time;
    // Linear orb expires at 2.6s; curved orb persists past 2.6s up to ~5.2s while curving laterally.
    assert!(
        flight >= secs(3.0) && flight <= secs(5.6) && max_dy > 50,
        "curved Illusory Orb must curve laterally (max_dy={max_dy}) and last 3.0..=5.6s (got {flight:?})"
    );
}

#[test]
fn puck_scepter_dream_coil_rapid_fire_launches_ranged_projectile_from_coil_center() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::Team;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [puck, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::PUCK)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .scepter(),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(350, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[puck, axe], secs(15.0));

    let coil_center = ARENA_WEST + Vec2::from_ints(50, 0);
    s.hero(puck)
        .cast_on(AbilityId::DREAM_COIL, coil_center)
        .until_cast();
    s.wait_for_effect(axe, EffectId::DREAM_COIL, secs(0.5));

    // Move Puck far away so only Scepter Dream Coil Rapid Fire can attack Axe.
    s.hero(puck)
        .at(ARENA_WEST - Vec2::from_ints(2000, 0))
        .hold();
    s.advance(ms(100));
    let hp_before = s.view(axe).hp;
    s.wait_until(
        secs(3.0),
        "Scepter Dream Coil launches ranged projectile",
        |s| {
            assert!(
                s.view(axe).hp >= hp_before
                    || s.view_of(puck)
                        .projectiles
                        .iter()
                        .any(|p| p.team == Team::Radiant && p.inflictor.is_none() && p.homing),
                "Scepter Dream Coil must launch a projectile before dealing damage"
            );
            s.view_of(puck)
                .projectiles
                .iter()
                .any(|p| p.team == Team::Radiant && p.inflictor.is_none() && p.homing)
        },
    );
    let origin = s
        .view_of(puck)
        .projectiles
        .iter()
        .find(|p| p.team == Team::Radiant && p.inflictor.is_none() && p.homing)
        .unwrap()
        .pos;
    assert!(
        origin.within(coil_center, Fixed::from_int(100)),
        "Rapid Fire projectile must originate at coil center {coil_center:?}, got {origin:?}"
    );
}

/// H3-003 (M2): Aether Lens adds 225 cast range to Waning Rift's 350 maximum distance.
#[test]
fn puck_waning_rift_blink_distance_scales_with_aether_lens() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_proto::RulePreset;
    use bota_proto::Vec2;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    const RIVER: Vec2 = Vec2::from_ints(8700, 8800);

    let (mut s, [puck, _axe]) = TestServer::arena([
        Seat::rad(HeroId::PUCK)
            .at(RIVER)
            .level(11)
            .max_abilities()
            .item(ItemId::AETHER_LENS),
        Seat::dire(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(1200, 0))
            .level(11)
            .max_abilities(),
    ])
    .preset(RulePreset::SoloMid)
    .seed(5)
    .build();

    let aim = s.view(puck).pos + Vec2::from_ints(500, 0);
    s.hero(puck)
        .cast_on(AbilityId::WANING_RIFT, aim)
        .until_cast();
    assert_eq!(s.view(puck).pos, aim);
}

/// H3-005 (M3): Two `puck_dream_coil` casts attach two independent Dream Coil modifiers.
/// Live Dota 7.42a Run 2: `puck_coil_count = 2`.
#[test]
fn puck_two_dream_coils_attach_independently_to_same_target() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::RulePreset;
    use bota_proto::StatusFlags;
    use bota_proto::Vec2;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    const RIVER: Vec2 = Vec2::from_ints(8700, 8800);

    let (mut s, [puck, axe]) = TestServer::arena([
        Seat::rad(HeroId::PUCK)
            .at(RIVER)
            .level(19)
            .max_abilities()
            .item("item_refresher"),
        Seat::dire(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(250, 0))
            .level(19),
    ])
    .preset(RulePreset::SoloMid)
    .seed(9)
    .passive()
    .build();

    let axe_pos = s.view(axe).pos;
    s.hero(puck)
        .cast_on(AbilityId::DREAM_COIL, axe_pos)
        .until_effect(axe, EffectId::DREAM_COIL);
    s.hero(puck).use_item("item_refresher").until_cast();
    s.hero(puck)
        .cast_on(AbilityId::DREAM_COIL, axe_pos)
        .until_cast();
    s.wait_status_end(axe, StatusFlags::STUNNED);

    assert_eq!(
        s.view(axe).effect_count(EffectId::DREAM_COIL),
        2,
        "Dota 7.42a: Two Refreshed Dream Coils must both stay attached independently"
    );
}
