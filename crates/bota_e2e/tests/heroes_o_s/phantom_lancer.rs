//! Phantom Lancer (`npc_dota_hero_phantom_lancer`) black-box causal E2E tests.

use bota_proto::{
    AbilityId as Ab, ControlKind, DamageKind, EffectId as Ef, Fixed, HeroId, Inflictor, ItemId,
    StatusFlags, Vec2,
};
use bota_testkit::{
    ARENA_WEST, ScenarioBuilder, SeatSpec, TestServer, assert_duration_approx, ms, secs,
};

const FOE_150: Vec2 = Vec2::from_ints(8150, 5000);
const FOE_350: Vec2 = Vec2::from_ints(8350, 5000);
const FOE_450: Vec2 = Vec2::from_ints(8450, 5000);
const FOE_500: Vec2 = Vec2::from_ints(8500, 5000);
const FOE_1100: Vec2 = Vec2::from_ints(9100, 5000);

#[test]
fn phantom_lancer_l1_stats_and_small_hull() {
    let (s, [pl, _foe]) = TestServer::arena_duel(HeroId::PHANTOM_LANCER, HeroId::PUDGE);
    let st = s.view(pl);
    assert_eq!(st.attack_damage_min, 52);
    assert_eq!(st.attack_damage_max, 62);
    assert_eq!(st.move_speed, Fixed::from_int(285));
    assert_eq!(st.attack_range, Fixed::from_int(225));
    assert_eq!(st.collision, Fixed::from_int(18));
    assert_eq!(st.bound, Fixed::from_int(8));
}

#[test]
fn illusory_armaments_snapshots_attack_damage_for_three_or_five_seconds() {
    for (talent, duration_secs) in [(false, 3.0), (true, 5.0)] {
        let mut spec = SeatSpec::radiant(HeroId::PHANTOM_LANCER)
            .at(ARENA_WEST)
            .level(if talent { 25 } else { 3 })
            .learn(Ab::SPIRIT_LANCE, 4)
            .item(ItemId::RAPIER);
        if talent {
            spec = spec.talent("special_bonus_unique_phantom_lancer_illusory_armaments_duration");
        }
        let (mut s, [pl, foe]) = ScenarioBuilder::new()
            .arena_defaults()
            .seats([spec, SeatSpec::dire(HeroId::PUDGE).at(FOE_450).level(15)])
            .build();
        s.hero(foe).control(foe, ControlKind::Disarm, secs(15.0));

        s.hero(pl).cast_on(Ab::SPIRIT_LANCE, foe).until_hit();
        let ill = s.require_unit(pl, |u| {
            u.is_illusion && u.hero == Some(HeroId::PHANTOM_LANCER)
        });
        let boosted_dmg = s.unit_view(ill).attack_damage;
        assert_duration_approx(
            s.unit_view(ill)
                .effect_duration(Ef::ILLUSORY_ARMAMENTS_BUFF)
                .expect("Illusory Armaments buff"),
            secs(duration_secs),
            ms(100),
            "Illusory Armaments duration",
        );

        // Drop Rapier and level PL up: illusion retains snapshotted damage until buff expires.
        s.hero(pl).drop_item(ItemId::RAPIER, ARENA_WEST).level(30);
        s.unit(ill).stop();
        s.advance(secs(duration_secs - 0.5));
        assert_eq!(
            s.unit_view(ill).attack_damage,
            boosted_dmg,
            "Illusory Armaments must preserve snapshotted damage while active"
        );
        s.wait_for_unit_effect_end(ill, Ef::ILLUSORY_ARMAMENTS_BUFF, secs(1.0));
        assert!(
            s.unit_view(ill).attack_damage < boosted_dmg,
            "Illusion damage must drop once Illusory Armaments expires"
        );
    }
}

#[test]
fn spirit_lance_damage_slow_illusion_bkb_linkens_lotus_and_counterspell() {
    // 1. Base hit: magical damage, -35% slow (280 -> 182 MS), spawns 1 illusion.
    let (mut s, [pl, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::PHANTOM_LANCER)
                .at(ARENA_WEST)
                .level(7)
                .learn(Ab::SPIRIT_LANCE, 4),
            SeatSpec::dire(HeroId::PUDGE).at(FOE_450),
        ])
        .build();
    let hp0 = s.view(foe).hp;
    let ms_before = s.view(foe).move_speed_f64();
    s.hero(pl).cast_on(Ab::SPIRIT_LANCE, foe).until_hit();
    s.wait_for_effect(foe, Ef::SPIRIT_LANCE_SLOW, secs(1.0));
    assert!(s.view(foe).hp < hp0);
    assert!(
        (s.view(foe).move_speed_f64() - ms_before * 0.65).abs() < 2.0,
        "Spirit Lance L4 -35% slow: before={ms_before}, after={}",
        s.view(foe).move_speed_f64()
    );
    assert_eq!(
        s.view(pl)
            .allied_illusions_of(HeroId::PHANTOM_LANCER)
            .count(),
        1
    );

    // 2. BKB: Magical damage hits (mitigated), slow is attached dormantly, NO illusion spawned.
    let (mut s_bkb, [pl2, foe2]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::PHANTOM_LANCER)
                .at(ARENA_WEST)
                .level(7)
                .learn(Ab::SPIRIT_LANCE, 4),
            SeatSpec::dire(HeroId::PUDGE)
                .at(FOE_450)
                .item("item_black_king_bar"),
        ])
        .build();
    s_bkb
        .hero(foe2)
        .use_item("item_black_king_bar")
        .until_cast();
    let bkb_ms = s_bkb.view(foe2).move_speed;
    let m_bkb = s_bkb.checkpoint();
    s_bkb.hero(pl2).cast_on(Ab::SPIRIT_LANCE, foe2).until_hit();
    s_bkb
        .events_for(pl2)
        .since(m_bkb)
        .damaged(foe2)
        .by(Inflictor::Ability(Ab::SPIRIT_LANCE))
        .kind(DamageKind::Magical)
        .assert_any();
    assert_eq!(
        s_bkb
            .view(pl2)
            .allied_illusions_of(HeroId::PHANTOM_LANCER)
            .count(),
        0
    );
    assert!(s_bkb.view(foe2).has_effect(Ef::SPIRIT_LANCE_SLOW));
    assert_eq!(
        s_bkb.view(foe2).move_speed,
        bkb_ms,
        "slow dormant under BKB"
    );

    // 3. Linken's Sphere blocks Spirit Lance completely (no damage, no slow, no illusion).
    let (mut s_link, [pl3, foe3]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::PHANTOM_LANCER)
                .at(ARENA_WEST)
                .level(7)
                .learn(Ab::SPIRIT_LANCE, 4),
            SeatSpec::dire(HeroId::PUDGE)
                .at(Vec2::from_ints(8650, 5000))
                .item(ItemId::LINKENS_SPHERE),
        ])
        .build();
    let m_link = s_link.checkpoint();
    s_link
        .hero(pl3)
        .cast_on(Ab::SPIRIT_LANCE, foe3)
        .until_cast();
    s_link.advance(secs(1.2));
    s_link
        .events_for(pl3)
        .since(m_link)
        .damaged(foe3)
        .assert_none();
    assert!(!s_link.view(foe3).has_effect(Ef::SPIRIT_LANCE_SLOW));
    assert_eq!(
        s_link
            .view(pl3)
            .allied_illusions_of(HeroId::PHANTOM_LANCER)
            .count(),
        0
    );
    assert!(!s_link.view(foe3).item_ready(ItemId::LINKENS_SPHERE));

    // 4. Lotus Orb reflects L4 Spirit Lance (8s illusion of reflector) without granting reflector Spirit Lance.
    let (mut s_lot, [pl4, foe4]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::PHANTOM_LANCER)
                .at(ARENA_WEST)
                .level(7)
                .learn(Ab::SPIRIT_LANCE, 4),
            SeatSpec::dire(HeroId::PUDGE)
                .at(FOE_450)
                .item(ItemId::LOTUS_ORB),
        ])
        .build();
    s_lot
        .hero(foe4)
        .use_item_on(ItemId::LOTUS_ORB, foe4)
        .until_cast();
    s_lot.hero(pl4).cast_on(Ab::SPIRIT_LANCE, foe4).until_hit();
    s_lot.wait_for_effect(pl4, Ef::SPIRIT_LANCE_SLOW, secs(2.0));
    assert!(s_lot.view(foe4).has_effect(Ef::SPIRIT_LANCE_SLOW));
    let reflected_ill = s_lot
        .view(foe4)
        .allied_illusions_of(HeroId::PUDGE)
        .next()
        .expect("Lotus reflected illusion of Pudge");
    assert_duration_approx(
        reflected_ill
            .effect_duration(Ef::ILLUSION)
            .expect("8s illusion"),
        secs(8.0),
        ms(100),
        "reflected L4 Spirit Lance illusion duration",
    );

    // 5. Anti-Mage Counterspell blocks original and reflects L4 Spirit Lance.
    let (mut s_am, [pl5, am]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::PHANTOM_LANCER)
                .at(ARENA_WEST)
                .level(7)
                .learn(Ab::SPIRIT_LANCE, 4),
            SeatSpec::dire(HeroId::ANTIMAGE)
                .at(FOE_450)
                .level(7)
                .learn(Ab::COUNTERSPELL, 4),
        ])
        .build();
    s_am.hero(am).cast(Ab::COUNTERSPELL).until_cast();
    let m_am = s_am.checkpoint();
    s_am.hero(pl5).cast_on(Ab::SPIRIT_LANCE, am).until_cast();
    s_am.wait_for_effect(pl5, Ef::SPIRIT_LANCE_SLOW, secs(2.0));
    s_am.events_for(pl5).since(m_am).damaged(am).assert_none();
    assert!(!s_am.view(am).has_effect(Ef::SPIRIT_LANCE_SLOW));
    assert_eq!(
        s_am.view(pl5)
            .allied_illusions_of(HeroId::PHANTOM_LANCER)
            .count(),
        0
    );
    assert_eq!(
        s_am.view(am).allied_illusions_of(HeroId::ANTIMAGE).count(),
        1
    );
}

#[test]
fn doppelganger_dispels_banishes_spawns_two_illusions_extends_ungathered_and_clears_trees() {
    let (mut s, [pl, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::PHANTOM_LANCER)
                .at(ARENA_WEST)
                .level(25)
                .learn(Ab::SPIRIT_LANCE, 4)
                .learn(Ab::DOPPELGANGER, 4),
            SeatSpec::dire(HeroId::NIGHT_STALKER)
                .at(FOE_350)
                .level(10)
                .learn(Ab::VOID, 4),
        ])
        .build();
    s.hero(foe).control(foe, ControlKind::Disarm, secs(15.0));

    // L25R (-3s CD: 10s -> 7s) + spawn 1 Spirit Lance illusion and move it far (ungathered, 1800u away).
    s.hero(pl).talent("special_bonus_unique_phantom_lancer_4");
    s.hero(pl).cast_on(Ab::SPIRIT_LANCE, foe).until_hit();
    let far_ill = s.require_unit(pl, |u| {
        u.is_illusion && u.hero == Some(HeroId::PHANTOM_LANCER)
    });
    let far_pos = ARENA_WEST + Vec2::from_ints(1800, 0);
    s.unit(far_ill).at(far_pos);
    let settled_far = s.unit_view(far_ill).pos;

    // Plant tree at landing destination and apply Void Basic-dispellable debuff to PL
    // (resolve PL by position in foe's view since live illusions hide seat ownership from enemies).
    let dest = ARENA_WEST + Vec2::from_ints(0, 200);
    s.plant_tree(pl, dest);
    let pl_pos = s.view(pl).pos;
    let pl_seen_by_foe = s
        .view_of(foe)
        .units()
        .find(|u| u.hero == Some(HeroId::PHANTOM_LANCER) && u.pos == pl_pos)
        .expect("real PL visible to foe")
        .id;
    s.hero(foe).cast_on(Ab::VOID, pl_seen_by_foe).until_cast();
    s.wait_for_status_end(pl, StatusFlags::STUNNED, secs(1.0));
    assert!(s.view(pl).has_effect(Ef::NIGHT_STALKER_VOID));

    // Cast Doppelganger: Basic Dispels, banishes PL out of world + invulnerable, extends ungathered illusion +2s.
    let ill_life_before = s.unit_view(far_ill).effect_remaining(Ef::ILLUSION).unwrap();
    s.hero(pl).cast_on(Ab::DOPPELGANGER, dest).until_cast();
    assert_duration_approx(
        s.view(pl).ability_cooldown_remaining(Ab::DOPPELGANGER),
        secs(7.0),
        ms(150),
        "L25R Doppelganger CD (7s)",
    );
    assert!(
        !s.view(pl).has_effect(Ef::NIGHT_STALKER_VOID),
        "Doppelganger Basic Dispels"
    );
    assert!(s.view(pl).is_out_of_game());
    assert!(s.view(pl).is_invulnerable());
    assert!(!s.unit_view(far_ill).has_effect(Ef::DOPPELGANGER_PHASE));
    let ill_life_after = s.unit_view(far_ill).effect_remaining(Ef::ILLUSION).unwrap();
    assert!(
        ill_life_after > ill_life_before + secs(1.5),
        "Doppelganger must extend ungathered illusion lifetime by +2s ({ill_life_after:?} vs {ill_life_before:?})"
    );

    // Wait for 1.0s banish to end: PL reappears near dest, tree is cleared, 2 new illusions spawned.
    s.wait_for_status_end(pl, StatusFlags::OUT_OF_GAME, secs(2.0));
    assert!(s.view(pl).dist_to(dest) <= 325.0);
    assert!(
        s.view_of(pl).planted_trees.iter().all(|&t| t != dest),
        "Doppelganger must clear trees at landing"
    );
    assert!(
        s.unit_view(far_ill).dist_to(settled_far) < 100.0
            && s.unit_view(far_ill).dist_to(dest) > 1000.0,
        "ungathered illusion stays far from Doppelganger landing"
    );
    // Total illusions = 1 ungathered + 2 new Doppelganger illusions = 3.
    assert_eq!(
        s.view(pl)
            .allied_illusions_of(HeroId::PHANTOM_LANCER)
            .count(),
        3
    );

    // Verify the two Doppelganger illusions are distinct (1 bright 100% taken + 1 fragile 600% taken).
    let doppel_ills: Vec<_> = s.find_units(pl, |u| {
        u.is_illusion && u.hero == Some(HeroId::PHANTOM_LANCER) && u.id != far_ill.id()
    });
    assert_eq!(doppel_ills.len(), 2);
    let mut taken: Vec<i32> = doppel_ills
        .iter()
        .map(|&ill| {
            let hp0 = s.unit_view(ill).hp;
            s.hero(foe).damage_on(ill, 100, DamageKind::Pure);
            hp0 - s.try_unit_view(ill).map_or(0, |u| u.hp)
        })
        .collect();
    taken.sort();
    assert_eq!(
        taken,
        vec![100, 600],
        "1 bright (100% taken) + 1 fragile (600% taken)"
    );

    // L10L (+125 cast range 575 -> 700): at 680u, untalented PL must walk >80u east; talented casts immediately.
    let aim_680 = ARENA_WEST + Vec2::from_ints(680, 0);
    s.hero(pl).at(ARENA_WEST).refresh();
    s.hero(pl).cast_on(Ab::DOPPELGANGER, aim_680).until_cast();
    assert!(
        s.view(pl).pos.x > ARENA_WEST.x + Fixed::from_int(80),
        "Untalented 575u Doppelganger must walk east before casting at 680u"
    );
    s.wait_for_status_end(pl, StatusFlags::OUT_OF_GAME, secs(2.0));
    s.hero(pl)
        .at(ARENA_WEST)
        .refresh()
        .talent("special_bonus_unique_phantom_lancer_doppelwalk_cast_range");
    s.hero(pl).cast_on(Ab::DOPPELGANGER, aim_680).until_cast();
    assert!(
        s.view(pl).dist_to(ARENA_WEST) < 20.0,
        "L10L 700u Doppelganger casts at 680u without walking (dist={})",
        s.view(pl).dist_to(ARENA_WEST)
    );
    s.wait_for_status_end(pl, StatusFlags::OUT_OF_GAME, secs(2.0));

    // ResetHero despawns all illusions cleanly.
    s.hero(pl).reset_hero();
    assert_eq!(
        s.view(pl)
            .allied_illusions_of(HeroId::PHANTOM_LANCER)
            .count(),
        0
    );
}

#[test]
fn phantom_rush_triggers_respects_break_toggle_and_scepter_pass_through() {
    let (mut s, [pl, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::PHANTOM_LANCER)
                .at(ARENA_WEST)
                .level(7)
                .learn(Ab::PHANTOM_RUSH, 4),
            SeatSpec::dire(HeroId::PUDGE).at(FOE_500),
        ])
        .build();
    let base_ms = s.view(pl).move_speed;

    // Issue attack within [275, 825]: rushes at 800 MS + phased, ends upon reaching attack range.
    let _ = s.hero(pl).attack(foe);
    s.wait_for_effect(pl, Ef::PHANTOM_RUSH_BOOST, secs(0.5));
    assert_eq!(s.view(pl).move_speed, Fixed::from_int(800));
    assert!(s.view(pl).is_phased());
    s.wait_for_effect_end(pl, Ef::PHANTOM_RUSH_BOOST, secs(2.0));
    assert_eq!(s.view(pl).move_speed, base_ms);

    // Break suppresses Phantom Rush without spending cooldown.
    s.hero(pl).at(ARENA_WEST).refresh();
    s.apply_pure_break(pl);
    let _ = s.hero(pl).attack(foe);
    s.advance(ms(150));
    assert!(!s.view(pl).has_effect(Ef::PHANTOM_RUSH_BOOST));
    assert!(s.view(pl).ability_ready(Ab::PHANTOM_RUSH));
    s.hero(pl).stop();
    s.wait_for_status_end(pl, StatusFlags::BROKEN, secs(5.0));

    // Toggle off suppresses Phantom Rush.
    s.hero(pl)
        .at(ARENA_WEST)
        .cast(Ab::PHANTOM_RUSH)
        .until_cast();
    let _ = s.hero(pl).attack(foe);
    s.advance(ms(150));
    assert!(!s.view(pl).has_effect(Ef::PHANTOM_RUSH_BOOST));

    // Scepter extends max range to 1350 and spawns 1 Juxtapose illusion per enemy passed through.
    let (mut s2, [pl2, passed, far_foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::PHANTOM_LANCER)
                .at(ARENA_WEST)
                .level(7)
                .learn(Ab::PHANTOM_RUSH, 4)
                .learn(Ab::JUXTAPOSE, 1)
                .scepter(),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(225, 75)),
            SeatSpec::dire(HeroId::PUDGE).at(FOE_1100),
        ])
        .build();
    let _ = s2.hero(pl2).attack(far_foe);
    s2.wait_for_effect(pl2, Ef::PHANTOM_RUSH_BOOST, secs(0.5));
    s2.advance(secs(0.6));
    assert_eq!(
        s2.view(pl2)
            .allied_illusions_of(HeroId::PHANTOM_LANCER)
            .count(),
        1,
        "Scepter Phantom Rush must spawn 1 Juxtapose illusion when passing through enemy"
    );
    let _ = passed;
}

#[test]
fn juxtapose_illusion_cap_shard_invis_and_attack_or_spell_break() {
    let (mut s, [pl, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .immortal_heroes(true)
        .seats([
            SeatSpec::radiant(HeroId::PHANTOM_LANCER)
                .at(ARENA_WEST)
                .level(18)
                .learn(Ab::JUXTAPOSE, 1)
                .item("item_moon_shard")
                .item("item_moon_shard"),
            SeatSpec::dire(HeroId::PUDGE).at(FOE_150).level(25),
        ])
        .build();
    s.hero(foe).control(foe, ControlKind::Disarm, secs(30.0));

    // Drive many attacks: Juxtapose spawns illusions and stays <= L1 cap (6).
    let mut saw_illusion = false;
    for _ in 0..20 {
        s.hero(pl).attack(foe).until_hit();
        let count = s
            .view(pl)
            .allied_illusions_of(HeroId::PHANTOM_LANCER)
            .count();
        assert!(count <= 6, "Juxtapose L1 cap (6) exceeded: {count}");
        if count > 0 {
            saw_illusion = true;
        }
    }
    assert!(saw_illusion, "Juxtapose must proc illusions on attacks");

    // Shard active: without Shard does nothing; with Shard grants invis (+15% MS) & decoy at cast pos.
    let (mut s2, [pl2, foe2]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::PHANTOM_LANCER)
                .at(ARENA_WEST)
                .level(6)
                .learn(Ab::SPIRIT_LANCE, 1)
                .learn(Ab::JUXTAPOSE, 1),
            SeatSpec::dire(HeroId::PUDGE).at(FOE_150),
        ])
        .build();
    s2.hero(foe2).control(foe2, ControlKind::Disarm, secs(15.0));
    s2.hero(pl2).try_cast(Ab::JUXTAPOSE).expect_any_rejected();

    s2.hero(pl2).shard();
    let cast_pos = s2.view(pl2).pos;
    s2.hero(pl2).cast(Ab::JUXTAPOSE).until_cast();
    assert!(s2.view(pl2).has_effect(Ef::JUXTAPOSE_INVIS));
    assert!(s2.view(pl2).is_invisible());
    assert!((s2.view(pl2).move_speed_f64() - 285.0 * 1.15).abs() < 1.0);
    let decoy = s2
        .view(pl2)
        .allied_illusions_of(HeroId::PHANTOM_LANCER)
        .next()
        .expect("Shard decoy");
    assert_eq!(decoy.pos, cast_pos);

    // Casting a spell breaks Juxtapose invisibility.
    s2.hero(pl2).cast_on(Ab::SPIRIT_LANCE, foe2).until_cast();
    assert!(!s2.view(pl2).has_effect(Ef::JUXTAPOSE_INVIS));

    // Releasing an attack also breaks Juxtapose invisibility.
    s2.hero(pl2).refresh().cast(Ab::JUXTAPOSE).until_cast();
    assert!(s2.view(pl2).has_effect(Ef::JUXTAPOSE_INVIS));
    s2.hero(pl2).attack(foe2).until_launched();
    s2.advance(ms(100));
    assert!(!s2.view(pl2).has_effect(Ef::JUXTAPOSE_INVIS));
    assert!(!s2.view(pl2).is_invisible());
}

#[test]
fn spirit_lance_l20_illusion_copies_scale_by_each_illusions_outgoing_share() {
    let (mut s, [pl, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::PHANTOM_LANCER)
                .at(ARENA_WEST)
                .level(20)
                .learn(Ab::SPIRIT_LANCE, 4)
                .learn(Ab::DOPPELGANGER, 4)
                .talent("special_bonus_unique_phantom_lancer_illusion_lances"),
            SeatSpec::dire(HeroId::PUDGE).at(FOE_500).level(15),
        ])
        .build();
    s.hero(foe).control(foe, ControlKind::Disarm, secs(15.0));

    // Doppelganger creates 1 decoy (0% dealt) and 1 illusion (20% dealt).
    s.hero(pl)
        .cast_on(Ab::DOPPELGANGER, ARENA_WEST)
        .until_cast();
    s.wait_for_status_end(pl, StatusFlags::OUT_OF_GAME, secs(2.0));
    assert_eq!(
        s.view(pl)
            .allied_illusions_of(HeroId::PHANTOM_LANCER)
            .count(),
        2
    );

    // Cast Spirit Lance: real hero hits for 280 pre-MR, 20%-dealt illusion lance hits for 22 pre-MR,
    // 0%-dealt decoy lance deals 0.
    let mark = s.checkpoint();
    s.hero(pl)
        .refresh()
        .cast_on(Ab::SPIRIT_LANCE, foe)
        .until_hit();
    s.advance(secs(1.0));
    let mut hits = s
        .events_for(pl)
        .since(mark)
        .damaged(foe)
        .by(Inflictor::Ability(Ab::SPIRIT_LANCE))
        .positive()
        .amounts();
    hits.sort_unstable();
    // Expect exactly 2 positive hits: small illusion lance (~16 after 25% MR) + real hero lance (~210 after 25% MR).
    assert_eq!(
        hits.len(),
        2,
        "decoy (0% dealt) must deal 0, bright (20% dealt) + hero must deal 2 positive hits: {hits:?}"
    );
    assert!(
        hits[0] < 30 && hits[1] > 150,
        "expected [illusion_copy, real_lance], got {hits:?}"
    );
}

#[test]
fn phantom_lancer_phantom_rush_view_on_flag_matches_enabled_state() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_testkit::TestServer;

    let (mut s, [pl, _axe]) = TestServer::arena_duel_at(HeroId::PHANTOM_LANCER, HeroId::AXE, 300);
    s.hero(pl).learn(AbilityId::PHANTOM_RUSH, 1);
    let initial = s
        .view(pl)
        .try_ability(AbilityId::PHANTOM_RUSH)
        .expect("rush")
        .on;
    s.hero(pl).cast(AbilityId::PHANTOM_RUSH);
    let toggled = s
        .view(pl)
        .try_ability(AbilityId::PHANTOM_RUSH)
        .expect("rush")
        .on;
    assert_eq!((initial, toggled), (true, false));
}

#[test]
fn phantom_lancer_illusory_armaments_not_disabled_by_break() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [pl, axe]) = TestServer::arena_duel_at(HeroId::PHANTOM_LANCER, HeroId::AXE, 120);
    s.hero(pl).learn(AbilityId::SPIRIT_LANCE, 1);
    s.apply_silver_edge_break(pl);
    s.hero(pl).cast_on(AbilityId::SPIRIT_LANCE, axe);
    s.wait_until(secs(1.0), "Spirit Lance spawns illusion", |s| {
        !s.illusions_of(pl).is_empty()
    });
    assert!(
        s.illusions_of(pl)
            .iter()
            .any(|&u| s.unit_view(u).has_effect(EffectId::ILLUSORY_ARMAMENTS_BUFF))
    );
}

#[test]
fn phantom_lancer_scepter_phantom_rush_illusions_do_not_spawn_juxtapose() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::TestServer;
    use bota_testkit::dist_units;
    use bota_testkit::east;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [pl, axe]) = TestServer::arena_duel_at(HeroId::PHANTOM_LANCER, HeroId::AXE, 1050);
    let axe_spot = east(ARENA_WEST, 1050);
    s.hero(pl)
        .scepter()
        .learn(AbilityId::PHANTOM_RUSH, 4)
        .learn(AbilityId::JUXTAPOSE, 1)
        .item(ItemId::MANTA)
        .use_item(ItemId::MANTA);
    s.hero(axe).stun(axe, secs(4.0));
    s.wait_until(secs(0.5), "Manta spawns illusions", |s| {
        !s.illusions_of(pl).is_empty()
    });
    s.hero(pl).at(east(ARENA_WEST, -2500));
    let ill = s.illusions_of(pl)[0];
    let init_ills = s.illusions_of(pl).len();
    s.unit(ill).attack(axe);
    let mut rushed = false;
    let mut max_ills = init_ills;
    for _ in 0..45 {
        s.advance(ms(34));
        if let Some(u) = s.try_unit_view(ill) {
            if u.has_effect(EffectId::PHANTOM_RUSH_BOOST) {
                rushed = true;
            }
            max_ills = max_ills.max(s.illusions_of(pl).len());
            if dist_units(u.pos, axe_spot) < 200 {
                break;
            }
        }
    }
    assert!(rushed);
    assert_eq!(max_ills, init_ills);
}
