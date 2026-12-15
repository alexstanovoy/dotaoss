//! Protocol-only causal E2E tests for Void Spirit (`npc_dota_hero_void_spirit`).

use dotaoss_core::{DOTA_ID, exact_attack_speed, move_towards};
use dotaoss_proto::{ModifierSpec, RulePreset, Target};
use dotaoss_scenarios::helpers::prelude::*;

fn me() -> Seat {
    Seat::rad(Hero::VOID_SPIRIT)
}

fn eastward(origin: Vec2) -> Target {
    Target::Vector {
        start: origin,
        end: east(origin, 100),
    }
}

#[test]
fn void_spirit_spawn_stats_and_intrinsic_edge_innate() {
    let (mut s, [vs, _foe]) = duel(me(), pudge_at(500));
    let (s1_armor, s1_mr, s1_as, s1_dmg) = {
        let st = s.view(vs);
        assert_eq!(st.attributes.strength, Fixed::from_int(22));
        assert_eq!(st.attributes.agility, Fixed::from_int(22));
        assert_eq!(st.attributes.intelligence, Fixed::from_int(24));
        assert_eq!(st.move_speed, Fixed::from_int(290));
        (
            st.armor,
            st.magic_resist,
            exact_attack_speed(st.as_view()),
            st.attack_damage_min,
        )
    };

    s.break_passives(vs, 2.s());
    let broken = s.view(vs);
    assert_eq!(s1_armor, broken.armor);
    assert_eq!(s1_mr, broken.magic_resist);
    assert_eq!(
        s1_as - exact_attack_speed(broken.as_view()),
        Fixed::from_ratio(66, 10),
        "Intrinsic Edge AS bonus"
    );
    assert_eq!(s1_dmg - broken.attack_damage_min, 5);
}

#[test]
fn aether_remnant_cast_range_pull_damage_and_reset() {
    let (mut s, [vs, foe]) = duel(
        me().level(15)
            .learn(Ab::AETHER_REMNANT, 4)
            .talent(TalentSlot(2)), // L15L +65 impact damage
        pudge_at(400),
    );
    s.hero(vs).control(vs, ControlKind::Root, 15.s());

    // Cast range check while rooted: 4000u out of range.
    s.measure(vs, |s| {
        s.hero(vs).cast_on(
            Ab::AETHER_REMNANT,
            Target::Vector {
                start: arena_east(4000),
                end: arena_east(5350),
            },
        );
        s.advance(0.6.s());
    })
    .casts()
    .by_seat(vs)
    .ability(Ab::AETHER_REMNANT)
    .assert_none();

    // Pulls enemy hero and deals 223 post-MR damage (240 + 65 through 27% MR).
    let foe_start = ARENA_WEST + Vec2::from_ints(400, -200);
    let rem_pos = ARENA_WEST + Vec2::from_ints(0, -200);
    s.hero(foe).at(foe_start);
    let hits = s
        .measure(vs, |s| {
            s.hero(vs)
                .cast_on(Ab::AETHER_REMNANT, eastward(rem_pos))
                .until_effect(foe, Ef::AETHER_REMNANT_PULL);
        })
        .damaged(foe)
        .by(Ab::AETHER_REMNANT)
        .amounts();
    assert_eq!(hits, [223]);
    s.advance(0.5.s());
    assert!(s.view(foe).pos.distance_squared(rem_pos) < foe_start.distance_squared(rem_pos));

    // ResetHero cleans up live pull immediately.
    s.hero(vs).reset_hero();
    s.expect_no_effect(foe, Ef::AETHER_REMNANT_PULL);
}

#[test]
fn aether_remnant_shard_burns_creeps_without_consuming_remnant() {
    let (mut s, [vs, _foe]) = duel(
        me().level(10).learn(Ab::AETHER_REMNANT, 4).shard(),
        pudge_at(1200),
    );
    let creep = s.spawn_demo_melee_creep(vs, Team::Dire, arena_east(350));
    s.hero(vs).stun(creep, 6.s());
    let hp0 = s.unit_view(creep).hp;
    let hits = s
        .measure(vs, |s| {
            s.hero(vs)
                .cast_on(Ab::AETHER_REMNANT, eastward(arena_east(200)))
                .until_cast();
            s.wait_until(2.s(), "first burn tick", |s| s.unit_view(creep).hp < hp0);
            assert_eq!(hp0 - s.unit_view(creep).hp, 60);
            s.advance(1.2.s());
        })
        .damaged(creep)
        .by(Ab::AETHER_REMNANT)
        .amounts();
    assert!(
        hits.len() >= 2 && hits.iter().all(|&d| d == 60),
        "hits={hits:?}"
    );
}

#[test]
fn aether_remnant_watch_path_reveals_invisible_hero_but_not_observer_ward() {
    let (mut s, [vs, foe]) = arena_fog([
        me().level(10).learn(Ab::AETHER_REMNANT, 1).shard(),
        pudge_at(1850).items(["item_invis_sword", "item_ward_observer"]),
    ]);
    let origin = arena_east(300);
    let hidden_at = origin + Vec2::from_ints(200, 125);
    let map = dotaoss_core::map_of(DOTA_ID);
    let ward_at = [(0, 60), (60, 0), (0, -60), (-60, 0), (80, 60)]
        .into_iter()
        .map(|(dx, dy)| hidden_at + Vec2::from_ints(dx, dy))
        .find(|&p| dotaoss_core::ward_placement_allowed(map, p))
        .unwrap_or(hidden_at + Vec2::from_ints(0, 60));
    s.hero(foe)
        .at(hidden_at)
        .use_item_on(Item::OBSERVER_WARD, ward_at)
        .until_cast()
        .use_item("item_invis_sword")
        .until_cast();
    s.wait_until(1.s(), "foe invisible", |s| s.view(foe).is_invisible());
    s.hero(vs)
        .cast_on(Ab::AETHER_REMNANT, eastward(origin))
        .until_cast()
        .at(arena_east(-3000));
    s.wait_until(1.2.s(), "watch path reveals invisible hero", |s| {
        s.entity_of(vs, foe).is_some()
    });
    assert!(
        !s.view_of(vs)
            .units()
            .any(|u| u.team == Team::Dire && u.kind == UnitKind::Ward)
    );
}

#[test]
fn aether_remnant_status_resist_halves_pull_duration() {
    let (mut s, [vs, foe]) = duel(me().level(10).learn(Ab::AETHER_REMNANT, 4), pudge_at(400));
    s.hero(vs).apply_modifier(
        foe,
        ModifierSpec {
            status_resist: 5000,
            ..ModifierSpec::NOMINAL
        },
        10.s(),
    );
    s.hero(vs)
        .cast_on(Ab::AETHER_REMNANT, eastward(arena_east(200)))
        .until_effect(foe, Ef::AETHER_REMNANT_PULL);
    let rem_dur = s
        .view(foe)
        .effect_duration(Ef::AETHER_REMNANT_PULL)
        .expect("pull duration");
    assert!(
        rem_dur >= 0.7.s() && rem_dur <= 0.9.s(),
        "50% status resist halves 1.6s pull to ~0.8s, got {rem_dur:?}"
    );
    s.wait_for_effect_end(foe, Ef::AETHER_REMNANT_PULL, 1.2.s());
}

#[test]
fn dissimilate_banishes_steers_portals_outer_ring_l25l_root_and_disjoints() {
    let (mut s, [vs, foe]) = arena_facing([
        me().level(25)
            .learn(Ab::DISSIMILATE, 4)
            .talent(TalentSlot(5)) // L20R outer ring (13 portals)
            .talent(TalentSlot(6)), // L25L 2.0s root
        pudge_at(520),
    ]);
    s.disarm_all(&[vs, foe], 15.s());
    let origin = s.view(vs).pos;
    let rad = (f64::from(s.view(vs).facing.brads) * std::f64::consts::TAU) / 65_536.0;
    let east_portal = origin
        + Vec2::from_ints(
            (520.0 * rad.cos()).round() as i32,
            (520.0 * rad.sin()).round() as i32,
        );
    s.hero(foe).at(east_portal + Vec2::from_ints(0, 150));
    let hits = s
        .measure(vs, |s| {
            s.hero(vs).cast(Ab::DISSIMILATE).until_cast();
            s.expect_effect(vs, Ef::DISSIMILATE_PHASE);
            assert!(s.view(vs).is_out_of_game());
            s.hero(vs).move_to(east_portal);
            s.wait_for_effect_end(vs, Ef::DISSIMILATE_PHASE, 2.s());
        })
        .damaged(foe)
        .by(Ab::DISSIMILATE)
        .amounts();
    assert!(!s.view(vs).is_out_of_game());
    assert!(s.view(vs).pos.within(east_portal, Fixed::from_int(16)));
    assert_eq!(hits, [252]);
    s.expect_effect(foe, Ef::DISSIMILATE_ROOT);
    assert!(s.view(foe).is_rooted());

    // Dissimilate disjoints incoming Storm Hammer.
    let (mut sd, [vsd, sven]) = duel(
        me().level(1).learn(Ab::DISSIMILATE, 1),
        sven_at(440).level(1).learn(Ab::STORM_BOLT, 1),
    );
    assert_no_ab_dmg(&mut sd, vsd, vsd, Ab::STORM_BOLT, |s| {
        s.hero(sven).cast_on(Ab::STORM_BOLT, vsd).until_cast();
        assert!(!s.view_of(vsd).projectiles.is_empty());
        s.hero(vsd).cast(Ab::DISSIMILATE).until_cast();
        s.wait_for_effect_end(vsd, Ef::DISSIMILATE_PHASE, 2.s());
    });
}

#[test]
fn resonant_pulse_barrier_scaling_scepter_charges_silence_and_old_pulse_origin() {
    let (mut s, [vs, foe]) = duel(
        me().level(15)
            .learn(Ab::RESONANT_PULSE, 4)
            .talent(TalentSlot(0)) // L10L +40 damage
            .talent(TalentSlot(3)) // L15R +20% barrier
            .scepter(),
        pudge_at(250),
    );
    assert_eq!(s.view(vs).ability(Ab::RESONANT_PULSE).charges, 2);

    let hits = s
        .measure(vs, |s| {
            s.hero(vs)
                .cast(Ab::RESONANT_PULSE)
                .until_effect(foe, Ef::RESONANT_PULSE_SILENCE);
        })
        .damaged(foe)
        .by(Ab::RESONANT_PULSE)
        .amounts();
    assert_eq!(s.view(vs).ability(Ab::RESONANT_PULSE).charges, 1);
    assert_eq!(hits, [183]);
    s.expect_effect(vs, Ef::RESONANT_PULSE_BARRIER);
    assert!(s.view(foe).is_silenced());

    // Wait for the return projectile from foe to top up the barrier before measuring attack soak.
    s.advance(0.4.s());
    // Physical attack damage is absorbed by Resonant Pulse's attack barrier.
    let hp0 = s.view(vs).hp;
    let barrier0 = s.view(vs).barrier_remaining(Ef::RESONANT_PULSE_BARRIER);
    s.hero(foe).attack(vs).until_hit();
    s.hero(foe).hold();
    assert_eq!(s.view(vs).hp, hp0);
    assert!(s.view(vs).barrier_remaining(Ef::RESONANT_PULSE_BARRIER) < barrier0);

    // Old Resonant Pulse keeps its origin and cannot credit the new cast's barrier.
    let (mut s2, [vs2, foe2]) = duel(
        me().level(12).learn(Ab::RESONANT_PULSE, 1).scepter(),
        pudge_at(420),
    );
    let hits2 = s2
        .measure(vs2, |s| {
            s.hero(vs2)
                .cast(Ab::RESONANT_PULSE)
                .until_cast()
                .at(arena_east(-1500))
                .refresh_hero(true, false)
                .cast(Ab::RESONANT_PULSE)
                .until_cast();
            s.advance(3.s());
        })
        .damaged(foe2)
        .by(Ab::RESONANT_PULSE)
        .amounts();
    assert_eq!(hits2, [44]);
    assert_eq!(
        s2.view(vs2).barrier_remaining(Ef::RESONANT_PULSE_BARRIER),
        40
    );
}

#[test]
fn astral_step_charges_dash_slow_pop_crit_no_cleave_purge_unseen_and_reset() {
    let (mut s, [vs, foe, secondary]) = arena_passive([
        me().level(25)
            .learn(Ab::ASTRAL_STEP, 3)
            .talent(TalentSlot(4)) // L20L -3s restore
            .talent(TalentSlot(7)) // L25R 140% crit
            .items([Item::DESOLATOR, Item::BATTLE_FURY]),
        pudge_at(400),
        Seat::dire(Hero::AXE).at(ARENA_WEST + Vec2::from_ints(450, 350)),
    ]);
    assert_eq!(s.view(vs).ability(Ab::ASTRAL_STEP).charges, 2);

    let dest = arena_east(800);
    let sec_hp0 = s.view(secondary).hp;
    let mark = s.checkpoint();
    s.hero(vs).cast_on(Ab::ASTRAL_STEP, dest).until_cast();

    assert_eq!(s.view(vs).ability(Ab::ASTRAL_STEP).charges, 1);
    assert!(s.view(vs).pos.within(dest, Fixed::from_int(2)));
    s.expect_effect(foe, Ef::ASTRAL_STEP_DEBUFF);
    assert_eq!(s.view(foe).move_speed, Fixed::from_int(100));
    s.expect_effect(foe, Ef::DESOLATOR_CORRUPTION);
    assert_eq!(s.view(secondary).hp, sec_hp0);

    // Delayed pop detonates after 1.25s for 241 Magical damage (330 through 27% MR).
    let pop_hits = s
        .measure(vs, |s| {
            s.wait_for_effect_end(foe, Ef::ASTRAL_STEP_DEBUFF, 2.s());
        })
        .damaged(foe)
        .by(Ab::ASTRAL_STEP)
        .amounts();
    assert_eq!(pop_hits, [241]);
    assert!(s.events_for(vs).since(mark).damaged(foe).total() > 350);

    // Dispelling Astral Step mark pops it immediately once and does NOT pop again later.
    s.hero(foe).set_pools(100, 100);
    s.hero(vs).cast_on(Ab::ASTRAL_STEP, ARENA_WEST).until_cast();
    s.expect_effect(foe, Ef::ASTRAL_STEP_DEBUFF);
    let purge_hits = s
        .measure(vs, |s| {
            s.dispel(foe, false, false);
        })
        .damaged(foe)
        .by(Ab::ASTRAL_STEP)
        .amounts();
    s.expect_no_effect(foe, Ef::ASTRAL_STEP_DEBUFF);
    assert_eq!(purge_hits, [241]);
    assert_no_ab_dmg(&mut s, vs, foe, Ab::ASTRAL_STEP, |s| {
        s.advance(1.5.s());
    });

    // ResetHero removes live Astral Mark and restores charges.
    s.hero(foe).set_pools(100, 100);
    s.hero(vs)
        .refresh_hero(true, true)
        .cast_on(Ab::ASTRAL_STEP, dest)
        .until_cast();
    s.expect_effect(foe, Ef::ASTRAL_STEP_DEBUFF);
    s.hero(vs).reset_hero();
    s.expect_no_effect(foe, Ef::ASTRAL_STEP_DEBUFF);

    // Aiming Astral Step at an unseen invisible unit does NOT dash or spend a charge.
    let (mut sf, [vsf, foef]) = arena_fog([
        me().level(25).learn(Ab::ASTRAL_STEP, 3),
        pudge_at(400).item("item_invis_sword"),
    ]);
    let foe_id = sf.entity_of(vsf, foef).unwrap();
    sf.hero(foef).use_item("item_invis_sword").until_cast();
    sf.wait_until(1.s(), "foe unseen", |s| s.entity_of(vsf, foef).is_none());
    let start_pos = sf.view(vsf).pos;
    sf.hero(vsf)
        .try_cast_on(Ab::ASTRAL_STEP, foe_id)
        .expect_any_rejected();
    assert_eq!(sf.view(vsf).pos, start_pos);
    assert_eq!(sf.view(vsf).ability(Ab::ASTRAL_STEP).charges, 2);
}

#[test]
fn void_spirit_shard_aether_remnant_true_sight_covers_gaze_segment() {
    const RIVER: Vec2 = Vec2::from_ints(7500, 7500);
    // VIS-05: Void Spirit Shard Aether Remnant True Sight covers gaze segment (620u from origin).
    let (mut s, [vs, riki]) = TestServer::arena([
        me().at(RIVER).level(7).learn(Ab::AETHER_REMNANT, 4).shard(),
        Seat::dire(Hero::RIKI)
            .at(RIVER + Vec2::from_ints(565, -565))
            .level(6)
            .learn(Ab::CLOAK_AND_DAGGER, 1),
    ])
    .with_fog()
    .build();
    s.advance(5.s());
    let riki_pos = s.view(riki).pos;
    let rem_start = move_towards(riki_pos, RIVER, Fixed::from_int(620));
    s.hero(vs)
        .at(move_towards(rem_start, RIVER, Fixed::from_int(200)));
    s.advance(100.ms());
    assert!(!s.can_see_seat(vs, riki));
    s.hero(vs)
        .cast_vector(Ab::AETHER_REMNANT, rem_start, riki_pos)
        .until_cast();
    s.advance(700.ms());
    s.hero(vs).at(Vec2::from_ints(3000, 3000));
    s.wait_until(1.s(), "gaze segment reveals Riki", |s| {
        s.can_see_seat(vs, riki)
    });
}

/// H3-266 (M6): `void_spirit_astral_step` instant attacks MUST NOT cleave.
#[test]
fn void_spirit_astral_step_instant_attacks_do_not_cleave() {
    const RIVER: Vec2 = Vec2::from_ints(8700, 8800);
    let (mut s, [vs, axe1, axe2]) = TestServer::arena([
        me().at(RIVER)
            .level(19)
            .max_abilities()
            .item(Item::BATTLE_FURY),
        Seat::dire(Hero::AXE).at(east(RIVER, 250)).level(26),
        Seat::dire(Hero::AXE).at(east(RIVER, 500)).level(26),
    ])
    .preset(RulePreset::SoloMid)
    .seed(20)
    .build();

    let sec_hp0 = s.view(axe2).hp;
    s.hero(vs)
        .cast_on(Ab::ASTRAL_STEP, east(RIVER, 220))
        .until_damage_on(axe1);
    assert!(s.view(axe1).hp < s.view(axe1).max_hp);
    assert_eq!(s.view(axe2).hp, sec_hp0);
}

/// Dota 7.42a: Resonant Pulse's physical barrier absorbs physical attacks but lets physical spells
/// (such as Bristleback Quill Spray) pass straight through.
#[test]
fn void_spirit_resonant_pulse_absorbs_physical_attacks_not_physical_spells() {
    let (mut s, [vs, bb]) = TestServer::arena([
        Seat::rad(Hero::VOID_SPIRIT)
            .level(18)
            .learn(Ab::RESONANT_PULSE, 4)
            .no_auto_attack(),
        Seat::dire(Hero::BRISTLEBACK)
            .east(150)
            .level(18)
            .learn(Ab::QUILL_SPRAY, 4)
            .no_auto_attack(),
    ])
    .passive()
    .build();

    s.hero(vs)
        .cast(Ab::RESONANT_PULSE)
        .until_effect(vs, Ef::RESONANT_PULSE_BARRIER);
    // Let the return projectile from Bristleback arrive so barrier_before is settled.
    s.advance(0.35.s());
    let barrier_before = s.view(vs).barrier_remaining(Ef::RESONANT_PULSE_BARRIER);
    let armor = s.view(vs).armor;

    // Quill Spray Lv4 base damage is 85 Physical (Void Spirit stands in front of Bristleback,
    // outside Prickly's rear/side cone), mitigated by Void Spirit's armor and bypassing the
    // attack-only barrier completely.
    let mark = s.checkpoint();
    s.hero(bb).cast(Ab::QUILL_SPRAY).until_hit_on(vs);
    let expected_quill = dotaoss_core::Damage::whole(85)
        .mitigate(Dk::Physical, armor, 0)
        .ceil();
    s.observe_damage_since(mark, vs)
        .by_ability(Ab::QUILL_SPRAY)
        .assert_eq(expected_quill);
    assert_eq!(
        s.view(vs).barrier_remaining(Ef::RESONANT_PULSE_BARRIER),
        barrier_before,
        "physical spell damage must not drain Resonant Pulse's attack barrier"
    );

    // Physical attack damage IS absorbed by the Resonant Pulse barrier.
    let hp_before_attack = s.view(vs).hp;
    s.hero(bb).attack(vs).until_hit();
    s.hero(bb).hold();
    assert!(s.view(vs).hp >= hp_before_attack);
    assert!(
        s.view(vs).barrier_remaining(Ef::RESONANT_PULSE_BARRIER) < barrier_before,
        "physical attack damage must drain Resonant Pulse's attack barrier"
    );
}

/// Void Spirit Dissimilate sets `silenced, muted, rooted, disarmed, invulnerable`
/// and leaves `debuff_immune`, `invisible`, and `phased` clear in Dota 7.42a build 6997.
#[test]
fn dotaoss_bug_void_spirit_dissimilate_status_flags() {
    use dotaoss_scenarios::helpers::ab_key as ab;
    use dotaoss_scenarios::helpers::hero_key as hero;
    use dotaoss_testkit::ARENA_WEST;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [vs, _axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_void_spirit"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("void_spirit_dissimilate"), 4)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(800)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(vs).cast(ab("void_spirit_dissimilate"));
    s.advance(0.6.s());

    let obs = s.observe(vs);
    obs.invulnerable.assert_true();
    obs.silenced.assert_true();
    obs.muted.assert_true();
    obs.rooted.assert_true();
    obs.invisible.assert_false();
    obs.debuff_immune.assert_false();
}

/// Void Spirit Aether Remnant pull must NOT set `stunned`.
///
/// - Dota `7.42a`: Aether Remnant deals impact damage (~167 dmg) and pulls the victim with
///   `stunned=false`.
/// - `DotaOSS`: `trigger_aether_remnant` applies `ModFlags::STUNNED` (`stunned=true`) for the pull.
/// - Root cause: `crates/dotaoss_server/src/game/systems/void_spirit.rs:661`.
/// - Bug class: Hero ability ModFlags over-application (spurious Stunned).
///
/// The remnant pulls a hero that walks into its gaze once it is active (`activation_delay`
/// 0.4 s): one standing in the gaze as it lands is not pulled in Dota. The remnant stands 650
/// east of Void Spirit and gazes 450 further east, 130 wide; Axe walks south across it 246 units
/// in front of the remnant, on ground Dota keeps (x 14144, y 4750..5500).
#[test]
#[ignore = "pv3 RED: W24 G-ARCH-4 motion (wire)"]
fn dotaoss_bug_void_spirit_aether_remnant_pull_wrongly_sets_stunned() {
    use dotaoss_scenarios::helpers::ab_key as ab;
    use dotaoss_scenarios::helpers::hero_key as hero;
    use dotaoss_testkit::ARENA_WEST;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::arena_east;

    let (mut s, [vs, axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_void_spirit"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("void_spirit_aether_remnant"), 4)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .at(dotaoss_proto::Vec2::from_ints(14144, 5500))
            .level(18)
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    let _ = s.hero(vs).cast_vector(
        ab("void_spirit_aether_remnant"),
        arena_east(650),
        arena_east(800),
    );
    let _ = s
        .hero(axe)
        .move_to(dotaoss_proto::Vec2::from_ints(14144, 4750));
    s.wait_for_damage_on(vs, axe, 4.s());
    s.observe(axe).stunned.assert_false();
}

/// Dota 7.42a lets Shadow Wave's physical spell damage bypass Resonant Pulse's attack barrier.
/// Resonant Pulse grants `BarrierKind::PhysicalAttack`, absorbing physical attacks only.
/// Bug class: barrier damage eligibility.
#[test]
fn dotaoss_bug_resonant_pulse_lets_physical_spell_damage_through() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::EffectId as Ef;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [void_spirit, dazzle]) = TestServer::arena([
        Seat::rad(HeroId::VOID_SPIRIT)
            .level(8)
            .learn(Ab::RESONANT_PULSE, 4)
            .passive(),
        Seat::dire(HeroId::DAZZLE)
            .east(150)
            .level(8)
            .learn(Ab::SHADOW_WAVE, 4)
            .passive(),
    ])
    .build();
    s.hero(void_spirit).cast(Ab::RESONANT_PULSE).until_cast();
    s.advance(700.ms());
    s.observe(void_spirit)
        .has_effect(Ef::RESONANT_PULSE_BARRIER)
        .assert_true();
    let hp_before = s.observe(void_spirit).hp;
    s.hero(dazzle).cast_on(Ab::SHADOW_WAVE, dazzle).until_cast();
    s.advance(200.ms());
    (hp_before - s.observe(void_spirit).hp).assert_gt(0);
}
