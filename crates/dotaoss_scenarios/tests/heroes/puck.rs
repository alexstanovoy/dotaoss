//! Puck (`npc_dota_hero_puck`) black-box causal E2E tests.

use std::cell::Cell;

use dotaoss_proto::{
    AbilityId as Ab, ControlKind, DamageKind, EffectId as Ef, HeroId, Inflictor, ItemId,
    ModifierSpec, StatusFlags, TalentSlot, Team,
};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Seat, arena_east};

use dotaoss_scenarios::helpers::{
    RIVER, arena, assert_dmg_by, dmg_amounts_by, fx, passive_arena, pt, solo_mid, solo_mid_passive,
};

fn puck() -> Seat {
    Seat::rad(HeroId::PUCK)
}

fn pudge(dx: i32) -> Seat {
    Seat::dire(HeroId::PUDGE).east(dx)
}

#[test]
fn puck_spawn_stats_and_puckish_disjoint_heals_hp_and_mana() {
    let (mut s, [puck, sven]) = arena([
        puck(),
        Seat::dire(HeroId::SVEN)
            .east(500)
            .level(7)
            .learn(Ab::STORM_BOLT, 4),
    ]);
    let st = s.view(puck);
    assert_eq!(
        (
            st.attributes.strength,
            st.attributes.agility,
            st.attributes.intelligence,
            st.move_speed,
            st.attack_range,
        ),
        (fx(17), fx(16), fx(23), fx(290), fx(550))
    );

    // Disjointing enemy hero spell projectile (Storm Bolt) restores 9% HP & Mana.
    s.hero(puck)
        .level(15)
        .learn(Ab::PHASE_SHIFT, 4)
        .set_pools(25, 25);
    let (max_hp, mp0) = (s.view(puck).max_hp, s.view(puck).mana);
    let healed = s
        .measure(puck, |s| {
            s.hero(sven).cast_on(Ab::STORM_BOLT, puck).until_launched();
            s.hero(puck).cast(Ab::PHASE_SHIFT).until_cast();
            s.wait_for_no_projectiles(puck, 1.s());
        })
        .heals()
        .on(puck)
        .by(Ab::PUCKISH)
        .total();
    assert_eq!(healed, max_hp * 9 / 100);
    assert!(s.view(puck).mana > mp0 + 20);

    // Disjointing a tower attack projectile does NOT trigger Puckish heal.
    let tower = s.tower(puck, Team::Dire, 1, 1);
    let t_pos = s.unit_view(tower).pos;
    s.hero(puck)
        .at(t_pos + pt(-450, 0))
        .refresh()
        .set_pools(40, 100);
    s.wait_until(2.s(), "Dire tower launches projectile at Puck", |s| {
        s.view_of(puck)
            .projectiles
            .iter()
            .any(|p| p.source == Some(tower.id()))
    });
    let tow_healed = s
        .measure(puck, |s| {
            s.hero(puck).cast(Ab::PHASE_SHIFT).until_cast();
            s.advance(150.ms());
        })
        .heals()
        .on(puck)
        .by(Ab::PUCKISH)
        .total();
    assert_eq!(tow_healed, 0);
}

#[test]
fn illusory_orb_vector_bend_alt_cast_straight_root_lock_and_ethereal_jaunt() {
    let (mut s, [puck, foe]) = arena([
        puck()
            .level(10)
            .learn(Ab::ILLUSORY_ORB, 4)
            .talent("special_bonus_unique_puck_orb_damage"),
        pudge(350).no_auto_attack(),
    ]);
    let aim = arena_east(800);
    let m = s.checkpoint();
    s.hero(puck)
        .cast_vector(Ab::ILLUSORY_ORB, aim, aim + pt(0, 200))
        .until_cast();
    s.wait_until(1.5.s(), "Illusory Orb impact + pulse hits foe", |s| {
        s.events_for(puck)
            .since(m)
            .damaged(foe)
            .by(Ab::ILLUSORY_ORB)
            .count()
            >= 2
    });

    // Root blocks Ethereal Jaunt; once Root expires, Jaunt teleports onto curved orb (y > start).
    s.hero(foe).control(puck, ControlKind::Root, 0.4.s());
    s.hero(puck)
        .try_cast(Ab::ETHEREAL_JAUNT)
        .expect_any_rejected();
    assert_eq!(s.view(puck).pos, ARENA_WEST);

    s.wait_status_end(puck, StatusFlags::ROOTED);
    s.hero(puck).cast(Ab::ETHEREAL_JAUNT).until_cast();
    assert!(s.view(puck).pos.x > ARENA_WEST.x + fx(300) && s.view(puck).pos.y > ARENA_WEST.y);

    // Alt-cast (toggle_auto) Illusory Orb flies straight (y unchanged on Jaunt).
    s.hero(puck)
        .at(ARENA_WEST)
        .refresh()
        .toggle_auto(Ab::ILLUSORY_ORB)
        .cast_vector(Ab::ILLUSORY_ORB, aim, aim + pt(0, 200))
        .until_cast();
    s.advance(0.6.s());
    s.hero(puck).cast(Ab::ETHEREAL_JAUNT).until_cast();
    assert_eq!(s.view(puck).pos.y, ARENA_WEST.y);
}

#[test]
fn waning_rift_blink_damage_silence_bkb_and_talents() {
    let (mut s, [puck, foe, immune]) = arena([
        puck()
            .level(25)
            .learn(Ab::WANING_RIFT, 4)
            .talent("special_bonus_unique_puck_7")
            .talent("special_bonus_unique_puck_6")
            .talent("special_bonus_unique_puck_2")
            .talent("special_bonus_unique_puck_rift_radius"),
        pudge(500),
        Seat::dire(HeroId::SVEN)
            .offset(500, 180)
            .item("item_black_king_bar"),
    ]);
    s.hero(immune).use_item("item_black_king_bar").until_cast();

    let log = s.measure(puck, |s| {
        s.hero(puck)
            .cast_on(Ab::WANING_RIFT, arena_east(500))
            .until_cast();
    });
    assert!(log.damaged(foe).by(Ab::WANING_RIFT).total() >= 210);
    log.damaged(immune).by(Ab::WANING_RIFT).assert_any();
    // On the 30 Hz tick grid the duration is exact.
    assert_eq!(
        s.view(puck).ability_cooldown_remaining(Ab::WANING_RIFT),
        10.s(),
        "L20R Waning Rift CD"
    );
    s.observe(puck).pos.assert_eq(arena_east(500));
    s.expect_status(foe, StatusFlags::SILENCED);
    s.expect_effect(immune, Ef::SILENCED);
    s.expect_no_status(immune, StatusFlags::SILENCED);
}

#[test]
fn phase_shift_banish_cancel_and_shard_instant_and_attack_bonus() {
    let (mut s, [puck, foe, far]) = arena([
        puck().level(7).learn(Ab::PHASE_SHIFT, 4).shard(),
        pudge(400).no_auto_attack(),
        Seat::dire(HeroId::SVEN).east(800),
    ]);

    let log = s.measure(puck, |s| {
        s.hero(puck).cast(Ab::PHASE_SHIFT).until_damage_on(foe);
    });
    log.damaged(foe).by(Ab::PHASE_SHIFT).assert_any();
    log.damaged(far).assert_none();
    s.expect_effect(puck, Ef::PHASE_SHIFT);
    s.expect_status(puck, StatusFlags::OUT_OF_GAME);
    s.expect_no_status(puck, StatusFlags::PHASED);

    // Rank 4 stays channeling past 1.0s; Move cancels channel.
    s.advance(1.1.s());
    assert!(s.view(puck).is_channeling());
    let _ = s.hero(puck).move_to(arena_east(100));
    s.wait_effect_end(puck, Ef::PHASE_SHIFT);
    s.expect_no_status(puck, StatusFlags::OUT_OF_GAME);

    // Normal attack also carries Shard Magical bonus damage.
    s.hero(puck)
        .attack(foe)
        .capture_hit()
        .damaged(foe)
        .by(Ab::PHASE_SHIFT)
        .kind(DamageKind::Magical)
        .assert_any();
}

#[test]
fn dream_coil_leash_break_scepter_rapid_fire_through_disarm_stun_status_resist_and_reset() {
    let (mut s, [puck, foe]) = passive_arena([
        puck()
            .level(25)
            .learn(Ab::DREAM_COIL, 3)
            .talent("special_bonus_unique_puck_coil_damage")
            .talent("special_bonus_unique_puck")
            .scepter(),
        pudge(300).level(25),
    ]);

    assert_dmg_by(&mut s, puck, foe, Ab::DREAM_COIL, |s| {
        s.hero(puck)
            .cast_on(Ab::DREAM_COIL, arena_east(300))
            .until_cast();
    });
    // On the 30 Hz tick grid the duration is exact.
    assert_eq!(
        s.view(puck).ability_cooldown_remaining(Ab::DREAM_COIL),
        40.s(),
        "L25R Dream Coil CD"
    );
    s.expect_effect(foe, Ef::DREAM_COIL);
    s.expect_status(foe, StatusFlags::LEASHED);
    s.expect_no_status(foe, StatusFlags::STUNNED);

    // Scepter rapid fire continues attacking while Puck is disarmed AND stunned.
    s.hero(foe).stun(puck, 2.s());
    s.measure(puck, |s| s.wait_for_damage_on(puck, foe, 2.s()))
        .damaged(foe)
        .by_attack()
        .assert_any();

    // Breaking coil (>600u) triggers break damage + stun.
    assert_dmg_by(&mut s, puck, foe, Ab::DREAM_COIL, |s| {
        s.hero(foe).at(arena_east(1000));
        s.wait_effect(foe, Ef::DREAM_COIL_BREAK_STUN);
    });
    s.expect_no_effect(foe, Ef::DREAM_COIL);

    // Status resistance leaves L1 Dream Coil's 5s leash as it is (Dota fixes the lifetime of the ultimate); ResetHero cleans up.
    let (mut s2, [puck2, foe2]) = arena([
        Seat::rad(HeroId::PUCK).level(6).learn(Ab::DREAM_COIL, 1),
        pudge(250),
    ]);
    s2.hero(foe2).apply_modifier(
        foe2,
        ModifierSpec {
            status_resist: 5000,
            ..ModifierSpec::NOMINAL
        },
        10.s(),
    );
    s2.hero(puck2)
        .cast_on(Ab::DREAM_COIL, arena_east(250))
        .until_cast();
    // On the 30 Hz tick grid the duration is exact.
    assert_eq!(
        s2.view(foe2).effect_remaining(Ef::DREAM_COIL).unwrap(),
        5.s(),
        "50% status resist leaves L1 Dream Coil at its full 5s"
    );
    s2.hero(puck2).reset_hero();
    s2.expect_no_status(foe2, StatusFlags::LEASHED);
}

#[test]
fn illusory_orb_pulses_around_its_current_position() {
    let damage_at = |distance: i32| {
        let (mut s, [puck, sven]) = arena([
            puck()
                .level(10)
                .learn(Ab::ILLUSORY_ORB, 4)
                .talent(TalentSlot(1)),
            Seat::dire(HeroId::SVEN).east(distance),
        ]);
        dmg_amounts_by(&mut s, puck, sven, Ab::ILLUSORY_ORB, |s| {
            s.hero(puck)
                .cast_on(Ab::ILLUSORY_ORB, arena_east(700))
                .until_cast();
            s.advance(2.2.s());
        })
    };
    assert_eq!(damage_at(115), vec![230]);
    assert_eq!(damage_at(350), vec![230, 7]);
}

#[test]
fn puck_dream_coil_does_not_apply_removed_initial_stun() {
    let (mut s, [puck, axe]) =
        passive_arena([puck().level(18).max_abilities(), Seat::dire(HeroId::AXE)]);
    let axe_pos = s.view(axe).pos;
    s.hero(puck)
        .cast_on(Ab::DREAM_COIL, axe_pos)
        .until_effect(axe, Ef::DREAM_COIL);
    s.expect_no_status(axe, StatusFlags::STUNNED);
    s.expect_status(axe, StatusFlags::LEASHED);
}

#[test]
fn puck_curved_illusory_orb_persists_past_linear_travel_time() {
    let (mut s, [puck, _]) = passive_arena([
        puck().level(18).max_abilities(),
        Seat::dire(HeroId::AXE).east(2000),
    ]);
    let start = arena_east(900);
    s.hero(puck)
        .cast_vector(Ab::ILLUSORY_ORB, start, start + pt(0, 400))
        .until_launched();
    let launch_time = s.game_time();
    let max_dy = Cell::new(0i32);
    s.wait_until(6.s(), "curved Illusory Orb expires", |s| {
        match s
            .view_of(puck)
            .projectiles
            .iter()
            .find(|p| p.inflictor == Some(Inflictor::Ability(Ab::ILLUSORY_ORB)))
        {
            Some(orb) => {
                max_dy.set(max_dy.get().max((orb.pos.y - ARENA_WEST.y).to_int()));
                false
            }
            None => true,
        }
    });
    let flight = s.game_time() - launch_time;
    // Linear orb expires at 2.6s; curved orb persists past 2.6s up to ~5.2s while curving laterally.
    assert!(flight >= 3.s() && flight <= 5.6.s() && max_dy.get() > 50);
}

#[test]
fn puck_scepter_dream_coil_rapid_fire_launches_ranged_projectile_from_coil_center() {
    let (mut s, [puck, axe]) = passive_arena([
        puck().level(18).max_abilities().scepter(),
        Seat::dire(HeroId::AXE).east(350),
    ]);
    let coil_center = arena_east(50);
    s.hero(puck)
        .cast_on(Ab::DREAM_COIL, coil_center)
        .until_effect(axe, Ef::DREAM_COIL);
    s.hero(puck).at(arena_east(-2000)).hold();
    s.advance(100.ms());
    let hp0 = s.view(axe).hp;
    let is_coil_atk = |p: &dotaoss_proto::ProjectileView| {
        p.team == Team::Radiant && p.inflictor.is_none() && p.homing
    };
    s.wait_until(3.s(), "Scepter Dream Coil launches projectile", |s| {
        let has_proj = s.view_of(puck).projectiles.iter().any(is_coil_atk);
        assert!(s.view(axe).hp >= hp0 || has_proj);
        has_proj
    });
    let origin = s
        .view_of(puck)
        .projectiles
        .iter()
        .find(|p| is_coil_atk(p))
        .unwrap()
        .pos;
    assert!(origin.within(coil_center, fx(100)));
}

/// H3-003 (M2): Aether Lens adds 225 cast range to Waning Rift's 350 maximum distance.
#[test]
fn puck_waning_rift_blink_distance_scales_with_aether_lens() {
    let (mut s, [puck, _]) = solo_mid(
        5,
        [
            puck()
                .at(RIVER)
                .level(11)
                .max_abilities()
                .item(ItemId::AETHER_LENS),
            Seat::dire(HeroId::AXE)
                .at(RIVER + pt(1200, 0))
                .level(11)
                .max_abilities(),
        ],
    );
    let aim = s.view(puck).pos + pt(500, 0);
    s.hero(puck).cast_on(Ab::WANING_RIFT, aim).until_cast();
    assert_eq!(s.view(puck).pos, aim);
}

/// H3-005 (M3): Two `puck_dream_coil` casts attach two independent Dream Coil modifiers.
#[test]
fn puck_two_dream_coils_attach_independently_to_same_target() {
    let (mut s, [puck, axe]) = solo_mid_passive(
        9,
        [
            puck()
                .at(RIVER)
                .level(19)
                .max_abilities()
                .item("item_refresher"),
            Seat::dire(HeroId::AXE).at(RIVER + pt(250, 0)).level(19),
        ],
    );
    let axe_pos = s.view(axe).pos;
    s.hero(puck)
        .cast_on(Ab::DREAM_COIL, axe_pos)
        .until_effect(axe, Ef::DREAM_COIL);
    s.hero(puck).use_item("item_refresher").until_cast();
    s.hero(puck).cast_on(Ab::DREAM_COIL, axe_pos).until_cast();
    s.wait_status_end(axe, StatusFlags::STUNNED);
    assert_eq!(s.view(axe).effect_count(Ef::DREAM_COIL), 2);
}

/// Puck Phase Shift sets `invulnerable` and leaves `debuff_immune` and `invisible` clear (Dota 7.42a build 6997).
#[test]
fn dotaoss_bug_puck_phase_shift_no_debuff_immune_or_invisible() {
    use dotaoss_scenarios::helpers::ab_key as ab;
    use dotaoss_scenarios::helpers::hero_key as hero;
    use dotaoss_testkit::ARENA_WEST;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [puck, _axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_puck"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("puck_phase_shift"), 4)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(600)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(puck).cast(ab("puck_phase_shift"));
    s.advance(0.5.s());

    let obs = s.observe(puck);
    obs.invulnerable.assert_true();
    obs.debuff_immune.assert_false();
    obs.invisible.assert_false();
}
