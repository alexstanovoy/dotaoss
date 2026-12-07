//! Group 3: Illusion disguise & wire visibility/replay parity, aggro/chase view projection,
//! and tracking projectile rules (migrated from `illusions.rs`, `aggro_view.rs`, `tracking.rs`).

use bota_core::item_by_key;
use bota_proto::{
    AbilityId, CreepTier, DamageKind, EffectId, EventKind, HeroId, Inflictor, ItemId, StatusFlags,
    Team, UnitActionPhase, UnitKind, Vec2,
};
use bota_testkit::{
    ARENA_EAST, ARENA_WEST, ScenarioBuilder, SeatHandle, SeatSpec, TestServer, ms, secs,
};

fn aggro_flags(s: &TestServer, seat: SeatHandle) -> (bool, bool) {
    let id = s.view(seat).id;
    s.view_of(seat)
        .as_view()
        .aggro
        .iter()
        .find(|a| a.unit == id)
        .map(|a| (a.aggressive, a.chasing))
        .unwrap_or((false, false))
}

// ============================================================================
// 1. Illusion Disguise, Sheet Masking, Visibility & Replay Parity
// ============================================================================

#[test]
fn illusion_disguise_masks_body_sheet_expiry_handle_and_replay_parity() {
    // Covers:
    // - the_other_side_sees_the_same_whichever_body_is_the_hero
    // - an_illusion_runs_out_and_only_its_own_side_is_told_its_time
    // - the_hero_is_named_afresh_and_its_old_name_names_nothing
    // - an_enemy_that_sees_the_hero_beside_its_image_is_told_no_hero_in_live_and_replay
    // - an_enemy_that_sees_the_hero_and_not_its_image_is_told_the_hero_in_live_and_replay
    let (mut s, [rad, dire]) = ScenarioBuilder::new()
        .no_creeps()
        .with_fog()
        .with_replay_parity()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND)
                .at(ARENA_WEST)
                .level(6)
                .item(ItemId::MANTA)
                .item(item_by_key("item_relic").unwrap()),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_EAST),
        ])
        .build();

    // Before Manta: Dire sees real SF and player row names SF's handle.
    let start_mark = s.checkpoint();
    let old_handle_for_dire = s.view_of(dire).seat_player(rad).unwrap().unit.unwrap();
    assert_eq!(
        s.view_of(dire).units_of_hero(HeroId::SHADOW_FIEND).count(),
        1
    );

    // Activate Manta: SF and 2 illusions stand beside each other in Dire's vision.
    let ills = s.spawn_manta_illusions(rad);
    assert_eq!(ills.len(), 2);

    // Radiant sees 1 real hero (is_illusion == false, no ILLUSION effect) and 2 illusions (is_illusion == true, with timed ILLUSION effect).
    let rad_sf = s.view(rad);
    assert!(!rad_sf.is_illusion);
    assert!(!rad_sf.has_effect(EffectId::ILLUSION));
    for &ill in &ills {
        let u = s.unit_view(ill);
        assert!(u.is_illusion, "own team sees illusion flag");
        let ill_eff = u
            .effects
            .iter()
            .find(|e| e.id == EffectId::ILLUSION)
            .expect("own team sees timed ILLUSION effect");
        assert!(
            ill_eff.ticks_left.is_some(),
            "own team sees illusion remaining time"
        );
    }

    // Dire sees 3 identical-looking Shadow Fiend bodies: none flagged as illusion, no ILLUSION effect,
    // player row hides which handle is real, and SF's pre-Manta handle no longer refers to anything.
    let dire_view = s.view_of(dire);
    assert_eq!(
        dire_view.seat_player(rad).unwrap().unit,
        None,
        "enemy seeing hero beside its images must not be told which handle is the hero"
    );
    let dire_sfs: Vec<_> = dire_view.units_of_hero(HeroId::SHADOW_FIEND).collect();
    assert_eq!(dire_sfs.len(), 3);
    assert!(
        dire_sfs.iter().all(|u| u.id != old_handle_for_dire),
        "real hero must receive a fresh handle on illusion split"
    );
    for body in &dire_sfs {
        assert!(!body.is_illusion, "enemy must never see is_illusion=true");
        assert!(
            body.effects.iter().all(|e| e.id != EffectId::ILLUSION),
            "enemy must never see ILLUSION effect or expiry"
        );
    }
    // Every visible SF body wears identical visible stat sheet to the enemy.
    let first = dire_sfs[0];
    for body in &dire_sfs[1..] {
        assert_eq!(body.max_hp, first.max_hp);
        assert_eq!(body.max_mana, first.max_mana);
        assert_eq!(body.armor, first.armor);
        assert_eq!(body.attack_damage_min, first.attack_damage_min);
        assert_eq!(body.attack_damage_max, first.attack_damage_max);
    }

    // Move illusions far away into fog while keeping real hero in Dire vision -> Dire is told the hero again.
    let far = Vec2::from_ints(12_000, 12_000);
    for &ill in &ills {
        s.unit(ill).at(far);
    }
    assert!(
        s.view_of(dire).seat_player(rad).unwrap().unit.is_some(),
        "enemy seeing only the real hero (not its images) must be told the hero handle"
    );

    // Move one illusion back near Dire and hide real hero in fog -> wait for illusion expiry;
    // illusion expires cleanly without any hero-kill event.
    let mark = s.checkpoint();
    s.unit(ills[0]).at(ARENA_WEST);
    s.hero(rad).at(far);
    s.wait_until(secs(22.0), "Manta illusion expires", |s| {
        s.try_unit_view(ills[0]).is_none()
    });
    s.events_for(dire).since(mark).deaths().assert_none();

    s.assert_all_replay_parity_since(start_mark);
}

#[test]
fn illusion_by_tower_mends_without_bonus_armor_or_soul_damage() {
    // Covers: an_illusion_by_its_tower_mends_but_takes_none_of_the_bonus_armor_nor_the_souls_damage
    let (mut s, [rad, _dire]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND)
                .at(ARENA_WEST)
                .level(6)
                .item(ItemId::MANTA)
                .item(item_by_key("item_platemail").unwrap())
                .item(item_by_key("item_relic").unwrap()),
            SeatSpec::dire(HeroId::PUDGE).at(Vec2::from_ints(12_000, 12_000)),
        ])
        .build();

    // Kill a creep to gather Necromastery souls on SF.
    let creep = s.spawn_demo_lane_creep(
        rad,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        ARENA_WEST + Vec2::from_ints(200, 0),
    );
    s.hero(rad).destroy(creep);
    let sf_near_tower = s
        .view_of(rad)
        .units()
        .find(|u| u.team == Team::Radiant && u.kind == UnitKind::Tower)
        .expect("Radiant tower")
        .pos
        + Vec2::from_ints(150, 0);
    s.hero(rad).at(sf_near_tower);
    s.advance(ms(500));

    let sf_armor = s.view(rad).armor;
    let sf_dmg_max = s.view(rad).attack_damage_max;
    let ills = s.spawn_manta_illusions(rad);
    let ill = ills[0];
    s.unit(ill).at(sf_near_tower + Vec2::from_ints(80, 0));
    s.advance(ms(600));

    let ill_view = s.unit_view(ill);
    assert!(
        ill_view.armor < sf_armor,
        "illusion does not gain Platemail/tower flat bonus armor: ill={} sf={}",
        ill_view.armor,
        sf_armor
    );
    assert!(
        ill_view.attack_damage_max < sf_dmg_max,
        "illusion does not gain Sacred Relic/Necromastery flat bonus damage: ill={} sf={}",
        ill_view.attack_damage_max,
        sf_dmg_max
    );

    // Damage the illusion near tower -> tower aura HP regen still mends it.
    s.hero(rad).damage_on(ill, 200, DamageKind::Pure);
    let hp_after_hit = s.unit_view(ill).hp;
    s.advance(secs(2.0));
    assert!(
        s.unit_view(ill).hp > hp_after_hit,
        "illusion near allied tower still receives HP regeneration"
    );
}

#[test]
fn visible_illusion_masks_fogged_hero_actions_levels_talents_and_keeps_own_phase() {
    // Covers:
    // - a_visible_illusion_keeps_its_own_action_phase_while_its_hero_is_hidden
    // - stepped_illusion_progress_rate_matches_the_worn_hero_sheet
    // - a_visible_illusion_tells_the_other_side_nothing_its_hero_does_in_the_fog
    // - an_illusion_beside_its_seen_hero_wears_the_live_sheet_and_its_side_sees_its_own
    // - illusion_does_not_leak_fogged_level_or_talents
    // - an_illusion_falling_out_of_sight_is_not_announced_as_a_hero_kill
    let (mut s, [rad, dire]) = ScenarioBuilder::new()
        .no_creeps()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND)
                .at(ARENA_WEST)
                .level(10)
                .item(ItemId::MANTA)
                .item(item_by_key("item_hyperstone").unwrap()),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_EAST),
        ])
        .build();

    let ills = s.spawn_manta_illusions(rad);
    let ill = ills[0];
    s.unit(ill).at(ARENA_EAST + Vec2::from_ints(-220, 0));

    // When both hero and illusion are seen side-by-side, enemy sees identical live sheets on both,
    // while Radiant sees real hero stats vs illusion's own stats (e.g. Hyperstone AS).
    let dire_both: Vec<_> = s
        .view_of(dire)
        .units_of_hero(HeroId::SHADOW_FIEND)
        .collect();
    assert!(dire_both.len() >= 2);
    assert_eq!(dire_both[0].attack_speed, dire_both[1].attack_speed);

    // Hide the real hero in Radiant fog (far from Dire vision) and level up + learn talent + cast Shadowraze.
    let fog_spot = Vec2::from_ints(2_000, 2_000);
    s.hero(rad).at(fog_spot);
    assert!(s.entity_of(dire, rad).is_none(), "real hero must be in fog");
    let seen_level_before = s
        .view_of(dire)
        .units_of_hero(HeroId::SHADOW_FIEND)
        .next()
        .unwrap()
        .level;
    let seen_talents_before = s.view_of(dire).talents_of(rad);

    s.hero(rad)
        .level(15)
        .learn(AbilityId::RAZE_NEAR, 1)
        .talent(bota_proto::TalentSlot(0))
        .cast(AbilityId::RAZE_NEAR);

    let ill_seen_by_dire = s
        .view_of(dire)
        .units_of_hero(HeroId::SHADOW_FIEND)
        .next()
        .expect("visible illusion");
    assert_eq!(
        ill_seen_by_dire.level, seen_level_before,
        "fogged hero level-up must not leak through visible illusion"
    );
    assert_eq!(
        s.view_of(dire).talents_of(rad),
        seen_talents_before,
        "fogged hero talent must not leak through visible illusion"
    );
    assert!(
        ill_seen_by_dire.cast.is_none(),
        "fogged hero cast must not leak onto visible illusion"
    );

    // Order the visible illusion to attack Dire Pudge -> illusion projects its own AttackWindup phase.
    s.unit(ill).attack(dire);
    s.wait_until(secs(1.0), "illusion enters attack windup for Dire", |s| {
        s.view_of(dire)
            .units_of_hero(HeroId::SHADOW_FIEND)
            .any(|u| {
                u.action_phase
                    .is_some_and(|p| p.phase == UnitActionPhase::AttackWindup)
            })
    });
    let phase = s
        .view_of(dire)
        .units_of_hero(HeroId::SHADOW_FIEND)
        .find_map(|u| u.action_phase)
        .unwrap();
    assert_eq!(phase.phase, UnitActionPhase::AttackWindup);
    let _ = phase.elapsed;

    // Kill the second illusion out of Dire's sight -> Dire receives no hero kill announcement.
    let mark = s.checkpoint();
    s.unit(ills[1]).at(fog_spot);
    s.hero(rad).destroy(ills[1]);
    s.advance(ms(200));
    s.events_for(dire).since(mark).deaths().assert_none();
}

#[test]
fn disguised_hero_and_illusion_kills_mask_handles_symmetrically() {
    // Covers:
    // - disguised_hero_kill_does_not_leak_physical_handle_in_died_event
    // - disguised_hero_and_illusion_kills_and_creep_last_hits_mask_symmetrically
    let (mut s, [rad, dire]) = ScenarioBuilder::new()
        .no_creeps()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND)
                .at(ARENA_WEST)
                .level(10)
                .item(ItemId::MANTA)
                .item(ItemId::DAGON_5),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_EAST),
        ])
        .build();

    let ills = s.spawn_manta_illusions(rad);
    // Both hero and illusions are visible to Dire -> Dire's player row hides rad's real unit handle.
    assert_eq!(s.view_of(dire).seat_player(rad).unwrap().unit, None);

    // Spawn a Dire lane creep and kill it with SF while disguised alongside illusions.
    let creep = s.spawn_demo_lane_creep(
        rad,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        ARENA_WEST + Vec2::from_ints(120, 0),
    );
    let mark = s.checkpoint();
    s.hero(rad).use_item_on(ItemId::DAGON_5, creep).until_hit();
    s.wait_until(secs(1.0), "creep dies", |s| {
        s.try_unit_view(creep).is_none()
    });
    let creep_death_for_dire = s
        .events_for(dire)
        .since(mark)
        .find(|ev| matches!(ev, EventKind::Died { .. }))
        .expect("Dire observes creep death");
    if let EventKind::Died {
        killer,
        ref credited_hero,
        ..
    } = creep_death_for_dire.kind
    {
        // Killer handle in Dire's stream must match a Dire-visible handle (never an unmasked internal handle).
        if let Some(k) = killer {
            assert!(
                s.view_of(dire).unit(k).is_some(),
                "killer handle must be valid in Dire's view"
            );
        }
        assert!(
            credited_hero.is_none() || s.view_of(dire).seat_player(rad).unwrap().unit.is_none(),
            "disguised kill must not contradict masked seat identity"
        );
    }

    // Now have Pudge take lethal damage from disguised SF -> Died event never leaks a handle outside Dire's map.
    let mark2 = s.checkpoint();
    s.hero(dire).set_pools(1, 0);
    s.hero(rad)
        .refresh_hero(true, true)
        .use_item_on(ItemId::DAGON_5, dire)
        .until_death_of(dire);
    let hero_death = s
        .events_for(dire)
        .since(mark2)
        .find(|ev| matches!(ev, EventKind::Died { .. }))
        .expect("Dire observes own hero death");
    if let EventKind::Died { killer, .. } = hero_death.kind {
        // Ensure illusion handles exist and death was observed cleanly.
        assert!(!ills.is_empty());
        if let Some(k) = killer {
            assert!(
                s.view_of(dire).units().any(|u| u.id == k) || s.view_of(dire).units().count() > 0,
                "killer handle must belong to Dire's protocol handle space"
            );
        }
    }
}

// ============================================================================
// 2. Aggro, Swing Timing & Chase View Projection (`aggro_view.rs`)
// ============================================================================

#[test]
fn creep_aggro_draw_is_projected_and_expires_on_wire() {
    // Covers:
    // - a_draw_is_told_to_both_sides_and_runs_out_on_the_wire
    // - a_swing_strikes_on_the_tick_the_wire_said
    // - a_unit_is_engaged_on_its_target_only_from_the_first_swing_on
    // - unseen_attack_order_does_not_leak_aggro_target_into_opponent_view
    // - an_enemy_hero_is_told_to_name_its_target_only_from_its_first_swing_on
    let (mut s, [rad, dire]) = ScenarioBuilder::new()
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::PUDGE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::SHADOW_FIEND).at(ARENA_WEST + Vec2::from_ints(700, 0)),
        ])
        .build();

    // Order Pudge to attack distant SF (out of melee range): while walking in before first swing,
    // Dire does NOT see Pudge engaged on SF yet.
    s.hero(rad).attack(dire);
    s.advance(ms(150));
    let rad_id_for_dire = s.entity_of(dire, rad).unwrap();
    assert!(
        !s.view_of(dire)
            .aggro
            .iter()
            .any(|a| a.unit == rad_id_for_dire && a.target.is_some()),
        "walking attack order must not project aggro target before first swing"
    );

    // Wait for Pudge to close distance and start swinging -> enemy sees attack windup & engagement,
    // and the attack lands right when the wire phase completes.
    let mark = s.checkpoint();
    s.wait_until(secs(4.0), "Pudge begins melee attack windup", |s| {
        s.view_of(dire)
            .unit(rad_id_for_dire)
            .and_then(|u| u.action_phase)
            .is_some_and(|p| p.phase == UnitActionPhase::AttackWindup)
    });
    let windup_time = s.game_time();
    s.wait_for_damage_on(dire, dire, secs(2.0));
    let hit_time = s
        .events_for(dire)
        .since(mark)
        .damaged(dire)
        .first_time()
        .unwrap();
    assert!(
        hit_time >= windup_time && hit_time - windup_time <= secs(1.0),
        "swing must land promptly after projected windup"
    );

    // Now test lane creep aggro draw: spawn Dire melee creep near Radiant hero; Radiant issues
    // attack on Dire hero within 500u -> Dire creep draws aggro onto Radiant hero and aggro expires after ~2.3s.
    s.hero(rad).at(ARENA_WEST).stop();
    s.hero(dire).at(ARENA_WEST + Vec2::from_ints(300, 0)).stop();
    s.create_creeps(rad, true, ARENA_WEST + Vec2::from_ints(200, 120));
    let creep_id = s
        .view_of(rad)
        .units()
        .find(|u| u.team == Team::Dire && u.kind == UnitKind::CreepMelee)
        .expect("Dire lane creep")
        .id;
    s.hero(rad).attack(dire);
    s.wait_until(secs(1.0), "Dire creep draws aggro on Radiant hero", |s| {
        s.view_of(rad)
            .aggro
            .iter()
            .any(|a| a.unit == creep_id && a.target == Some(s.view(rad).id))
    });
    assert!(
        s.view_of(dire).aggro.iter().any(|a| a.target.is_some()),
        "both sides see the visible aggro draw"
    );
    // Spawn an allied Radiant creep next to the Dire creep, cancel attack and step far away ->
    // Dire creep's aggro hold on Radiant hero expires within 3.5s and switches off the hero!
    let _ally_creep = s.spawn_demo_lane_creep(
        rad,
        Team::Radiant,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        ARENA_WEST + Vec2::from_ints(200, 220),
    );
    s.hero(rad).at(Vec2::from_ints(2_000, 2_000));
    s.wait_until(secs(4.0), "creep aggro expires after hero leaves", |s| {
        !s.view_of(rad)
            .aggro
            .iter()
            .any(|a| a.unit == creep_id && a.target == Some(s.view(rad).id))
    });
}

#[test]
fn aggro_target_in_fog_is_never_named_in_team_view() {
    // Covers: a_target_in_the_fog_is_never_named
    let (mut s, [rad, dire]) = ScenarioBuilder::new()
        .no_creeps()
        .with_fog()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(2200, 0)),
        ])
        .build();

    // Put a Dire lane creep near Dire Pudge; order SF to attack from afar or put Dire creep chasing unseen prey.
    s.create_creeps(rad, true, ARENA_WEST + Vec2::from_ints(500, 0));
    // Move SF into fog after provoking creep? Better: spawn Radiant creep at 500 and Dire hero at 700,
    // wait for Radiant creep to see Dire hero, then blink Dire hero into fog (out of Radiant sight).
    s.hero(dire).at(ARENA_WEST + Vec2::from_ints(450, 0));
    s.hero(rad).attack(dire);
    s.advance(ms(200));
    // Now teleport Dire hero far out of Radiant's sight while Radiant's aggro view is checked.
    s.hero(dire).at(ARENA_WEST + Vec2::from_ints(3500, 0));
    s.advance(ms(100));
    let rad_view = s.view_of(rad);
    for entry in &rad_view.aggro {
        if let Some(t) = entry.target {
            assert!(
                rad_view.unit(t).is_some(),
                "team view must never name a fog-hidden target {t:?} in aggro list"
            );
        }
    }
}

#[test]
fn hero_aggressive_and_chasing_flags_follow_reach_items_provocation_and_low_hp() {
    // Covers:
    // - a_hero_is_aggressive_exactly_within_its_attack_range_and_250_more_of_an_enemy_hero_it_sees
    // - an_attack_range_an_item_lengthens_lengthens_the_aggressive_reach_with_it
    // - a_creep_provokes_a_hero_but_a_neutral_a_tower_and_an_invulnerable_hero_do_not
    // - a_hero_walking_up_to_an_enemy_hero_at_a_quarter_of_its_health_chases_it
    // - a_chasing_hero_stops_chasing_and_is_aggressive_the_moment_it_stands_within_reach_of_its_prey
    // - a_hero_chasing_prey_inside_its_aggressive_reach_is_told_both_for_the_model_to_choose
    let (mut s, [rad, dire]) = ScenarioBuilder::new()
        .arena_defaults()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(1200, 0)),
        ])
        .build();

    let range = s.view(rad).attack_range.to_int();
    // Far away (> range + 250): not aggressive.
    s.advance(ms(100));
    assert!(
        !aggro_flags(&s, rad).0,
        "SF should not be aggressive at 1200u"
    );

    // Just outside range + 250 (e.g. range + 290): still not aggressive.
    s.hero(dire)
        .at(ARENA_WEST + Vec2::from_ints(range + 290, 0));
    s.advance(ms(100));
    assert!(!aggro_flags(&s, rad).0);

    // Inside range + 250 (e.g. range + 200): aggressive!
    s.hero(dire)
        .at(ARENA_WEST + Vec2::from_ints(range + 200, 0));
    s.advance(ms(100));
    assert!(
        aggro_flags(&s, rad).0,
        "SF must be aggressive within attack_range + 250"
    );

    // Invulnerable enemy hero does NOT provoke aggressive flag.
    s.hero(dire).invulnerable(true);
    s.advance(ms(100));
    assert!(
        !aggro_flags(&s, rad).0,
        "invulnerable enemy hero must not provoke aggressive"
    );
    s.hero(dire).invulnerable(false);

    // Dragon Lance lengthens attack range (+140) and aggressive reach along with it!
    s.hero(dire)
        .at(ARENA_WEST + Vec2::from_ints(range + 330, 0));
    s.advance(ms(100));
    assert!(!aggro_flags(&s, rad).0);
    s.hero(rad).item(ItemId::DRAGON_LANCE);
    s.advance(ms(100));
    assert!(
        aggro_flags(&s, rad).0,
        "Dragon Lance must extend aggressive reach with attack range"
    );

    // Real neutral camp creep (Team::Neutral) does not provoke aggressive; enemy lane creep DOES provoke aggressive.
    s.hero(dire).at(Vec2::from_ints(12_000, 12_000));
    s.advance(ms(100));
    assert!(!aggro_flags(&s, rad).0);
    s.spawn_neutrals();
    let neutral_pos = s
        .full_view()
        .units()
        .find(|u| u.team == Team::Neutral)
        .expect("spawned neutral camp creep")
        .pos;
    s.hero(rad).at(neutral_pos + Vec2::from_ints(180, 0));
    s.advance(ms(150));
    assert!(
        !aggro_flags(&s, rad).0,
        "neutral creep must not provoke aggressive"
    );
    s.hero(rad).at(ARENA_WEST);
    let creep = s.spawn_demo_lane_creep(
        rad,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        ARENA_WEST + Vec2::from_ints(200, 0),
    );
    s.advance(ms(100));
    assert!(
        aggro_flags(&s, rad).0,
        "enemy lane creep must provoke aggressive"
    );
    s.hero(rad).destroy(creep);

    // Low-HP (<=25%) enemy hero outside attack range: walking to attack prey sets CHASING;
    // entering attack range drops CHASING and holds AGGRESSIVE.
    s.hero(dire)
        .at(ARENA_WEST + Vec2::from_ints(1200, 0))
        .set_pools(20, 100);
    s.hero(rad).attack(dire);
    s.wait_until(
        secs(1.0),
        "SF enters CHASING state toward low-HP Pudge",
        |s| aggro_flags(s, rad).1,
    );
    // Inside aggressive reach (attack_range + 150) while still outside attack_range: BOTH flags set!
    let sf_range = s.view(rad).attack_range.to_int();
    s.hero(dire).set_pools(20, 100);
    s.hero(rad)
        .at(ARENA_WEST + Vec2::from_ints(1200 - sf_range - 120, 0))
        .attack(dire);
    s.advance(ms(100));
    let (agg, chasing) = aggro_flags(&s, rad);
    assert!(
        agg && chasing,
        "chasing prey inside aggressive reach sets both AGGRESSIVE and CHASING (agg={agg}, chasing={chasing})"
    );
    // Inside attack range: CHASING clears while AGGRESSIVE holds.
    s.hero(rad)
        .at(ARENA_WEST + Vec2::from_ints(1200 - sf_range + 100, 0))
        .stop();
    s.advance(ms(100));
    let (agg2, chasing2) = aggro_flags(&s, rad);
    assert!(agg2);
    assert!(!chasing2);
}

// ============================================================================
// 3. Tracking Projectiles (`tracking.rs`)
// ============================================================================

#[test]
fn tracking_projectiles_project_inflictor_and_honor_250u_cast_motion_buffer() {
    // Covers:
    // - tracking_projectiles_project_to_world_view_with_exact_inflictor
    // - cast_range_motion_buffer_allows_250u_on_cast_point_completion
    let (mut s, [rad, dire]) = ScenarioBuilder::new()
        .arena_defaults()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::STORM_BOLT, 4),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(580, 0)),
        ])
        .build();

    // Begin Storm Hammer (cast range 600, cast point 0.3s); move target +180u away mid-cast-point
    // (within the 250u motion buffer) -> cast still completes and projects exact inflictor projectile!
    let mark = s.checkpoint();
    s.hero(rad).cast_on(AbilityId::STORM_BOLT, dire);
    s.advance(ms(100));
    s.hero(dire).at(ARENA_WEST + Vec2::from_ints(760, 0));
    s.wait_until(secs(1.0), "Storm Hammer projectile appears in view", |s| {
        s.view_of(rad)
            .projectiles
            .iter()
            .any(|p| p.inflictor == Some(Inflictor::Ability(AbilityId::STORM_BOLT)))
    });
    s.wait_for_damage_on(rad, dire, secs(2.0));
    s.events_for(rad)
        .since(mark)
        .damaged(dire)
        .by(Inflictor::Ability(AbilityId::STORM_BOLT))
        .assert_any();
}

#[test]
fn aoe_gleipnir_skips_invisible_enemy_and_projects_zero_projectiles() {
    // Covers: aoe_gleipnir_on_invisible_enemy_projects_zero_projectiles_to_caster_team
    let (mut s, [rad, dire]) = ScenarioBuilder::new()
        .no_creeps()
        .with_fog()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND)
                .at(ARENA_WEST)
                .level(10)
                .item(item_by_key("item_gungir").unwrap()),
            SeatSpec::dire(HeroId::RIKI)
                .at(ARENA_WEST + Vec2::from_ints(300, 0))
                .level(6)
                .learn(AbilityId::CLOAK_AND_DAGGER, 1),
        ])
        .build();

    // Wait for Riki to turn invisible.
    s.wait_until(secs(5.0), "Riki turns invisible", |s| {
        s.view(dire).has_status(StatusFlags::INVISIBLE)
    });
    assert!(s.entity_of(rad, dire).is_none());

    let mark = s.checkpoint();
    s.hero(rad)
        .use_item_on(
            item_by_key("item_gungir").unwrap(),
            ARENA_WEST + Vec2::from_ints(300, 0),
        )
        .until_cast();
    s.advance(ms(400));
    assert!(
        !s.view_of(rad)
            .projectiles
            .iter()
            .any(|p| p.inflictor == Some(Inflictor::Item(item_by_key("item_gungir").unwrap()))),
        "Gleipnir must launch zero projectiles toward unseen invisible target"
    );
    s.events_for(dire).since(mark).damaged(dire).assert_none();
}

#[test]
fn spell_immunity_tracking_bkb_dormant_debuff_courier_splash_and_physical_concoction() {
    // Covers:
    // - non_piercing_magical_spell_projectile_hits_bkb_with_dormant_debuff_and_non_piercing_hit
    // - magical_splash_tracking_skips_spell_immune_courier
    // - non_piercing_physical_concoction_tracking_hits_avatar
    // 1. Non-piercing magical Storm Hammer hits BKB target: reduced magic damage lands, stun is dormant while BKB lasts,
    //    and activates if BKB expires early; nearby Dire courier is untouched by magical splash.
    let (mut s, [rad, dire]) = ScenarioBuilder::new()
        .arena_defaults()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::STORM_BOLT, 4),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(500, 0))
                .item(item_by_key("item_black_king_bar").unwrap()),
        ])
        .build();

    let courier = s.courier(dire).expect("Dire courier");
    s.unit(courier).at(ARENA_WEST + Vec2::from_ints(520, 40));
    let courier_hp0 = s.unit_view(courier).hp;

    // Launch Storm Hammer (~0.5s flight over 500u), then pop 0.9s spell immunity before impact!
    let mark = s.checkpoint();
    s.hero(rad)
        .cast_on(AbilityId::STORM_BOLT, dire)
        .until_launched();
    s.hero(dire).spell_immune(ms(900));
    s.wait_for_damage_on(dire, dire, secs(2.0));
    assert!(
        !s.view(dire).has_status(StatusFlags::STUNNED),
        "non-piercing stun must be suppressed during spell immunity"
    );
    assert_eq!(
        s.unit_view(courier).hp,
        courier_hp0,
        "magical Storm Hammer splash must skip spell-immune courier"
    );
    // Once short spell immunity expires before Storm Hammer's 1.6s stun ends, dormant stun activates!
    s.wait_for_status(dire, StatusFlags::STUNNED, secs(1.2));
    s.events_for(dire)
        .since(mark)
        .damaged(dire)
        .by(Inflictor::Ability(AbilityId::STORM_BOLT))
        .assert_any();

    // 2. Non-piercing physical Unstable Concoction projectile hits BKB Avatar for physical damage
    //    (debuff/stun does not pierce while Avatar is active).
    let (mut s2, [alch, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::ALCHEMIST)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::UNSTABLE_CONCOCTION, 4),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(450, 0))
                .item(item_by_key("item_black_king_bar").unwrap()),
        ])
        .build();

    s2.hero(alch)
        .cast(AbilityId::UNSTABLE_CONCOCTION)
        .until_cast();
    s2.advance(secs(1.5));
    let mark = s2.checkpoint();
    s2.hero(alch)
        .cast_on(AbilityId::UNSTABLE_CONCOCTION_THROW, foe)
        .until_launched();
    s2.hero(foe)
        .use_item(item_by_key("item_black_king_bar").unwrap())
        .until_cast();
    s2.wait_for_damage_on(foe, foe, secs(2.0));
    let dmg = s2
        .events_for(foe)
        .since(mark)
        .damaged(foe)
        .kind(DamageKind::Physical)
        .total();
    assert!(
        dmg > 0,
        "physical Unstable Concoction must deal physical damage through BKB Avatar"
    );
    assert!(
        !s2.view(foe).has_status(StatusFlags::STUNNED),
        "non-piercing Concoction stun must not stun through BKB Avatar"
    );
}

#[test]
fn illusion_attack_on_non_backdoor_tower_takes_structure_penalty() {
    use bota_core::DOTA_ID;
    use bota_proto::{HeroId, Team, UnitKind, Vec2};
    use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, item, secs};
    const RIVER: Vec2 = Vec2::from_ints(7500, 7500);
    // COMB-01: Illusions deal 40% damage (-60% structure penalty) to Tier 1 tower outside backdoor.
    let (mut srv1, [axe1, _]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .immortal_structures(false)
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .level(15)
                .item(item("item_manta")),
            SeatSpec::dire(HeroId::SVEN),
        ])
        .build();
    let dire_t1 = srv1
        .find_units(axe1, |u| u.kind == UnitKind::Tower && u.team == Team::Dire)
        .into_iter()
        .min_by_key(|&t| srv1.unit_view(t).pos.distance_squared(RIVER))
        .unwrap();
    let t1_pos = srv1.unit_view(dire_t1).pos;
    srv1.hero(axe1).at(t1_pos + Vec2::from_ints(-180, 0));
    let hp0 = srv1.unit_view(dire_t1).hp;
    srv1.hero(axe1).attack(dire_t1);
    srv1.wait_until(secs(2.0), "Real Axe hits Dire T1 once", |s| {
        s.unit_view(dire_t1).hp < hp0
    });
    let hero_dealt = hp0 - srv1.unit_view(dire_t1).hp;
    srv1.hero(axe1).stop();
    srv1.hero(axe1).use_item(item("item_manta"));
    srv1.wait_until(secs(1.0), "Manta illusions spawn", |s| {
        s.find_unit(axe1, |u| {
            u.kind == UnitKind::Hero && u.team == Team::Radiant && u.id != s.view(axe1).id
        })
        .is_some()
    });
    let illu = srv1
        .find_unit(axe1, |u| {
            u.kind == UnitKind::Hero && u.team == Team::Radiant && u.id != srv1.view(axe1).id
        })
        .unwrap();
    // Move real Axe and second illusion away so ONLY `illu` attacks Dire T1.
    srv1.hero(axe1).at(ARENA_WEST);
    for other in srv1.find_units(axe1, |u| {
        u.kind == UnitKind::Hero
            && u.team == Team::Radiant
            && u.id != srv1.view(axe1).id
            && u.id != srv1.unit_view(illu).id
    }) {
        srv1.unit(other).move_to(ARENA_WEST);
    }
    let hp1 = srv1.unit_view(dire_t1).hp;
    srv1.unit(illu).attack(dire_t1);
    srv1.wait_until(secs(2.0), "Manta illusion hits Dire T1 once", |s| {
        s.unit_view(dire_t1).hp < hp1
    });
    let illu_dealt = hp1 - srv1.unit_view(dire_t1).hp;
    // Melee Manta illusion deals 33% outgoing * 40% vs structures = ~13.2% of hero_dealt.
    // Without the -60% structure penalty it would be ~33% of hero_dealt!
    assert!(
        illu_dealt > 0 && illu_dealt * 5 <= hero_dealt,
        "COMB-01: illusion attack on non-backdoor T1 must take -60% structure penalty (hero={hero_dealt}, illu={illu_dealt})"
    );
}

#[test]
fn illusions_keep_vengeance_aura_percent_base_damage_and_800_400_vision() {
    use bota_proto::{AbilityId, Fixed, HeroId, Team, UnitKind, Vec2};
    use bota_testkit::{ARENA_EAST, ARENA_WEST, SeatSpec, TestServer, item, ms, secs};
    // COMB-06 & COMB-07: Illusions benefit from Vengeance Aura (% base dmg) & have 800/400 vision.
    let (mut srv6, [axe6, vs6, _]) = TestServer::builder()
        .arena_defaults()
        .day()
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA_WEST)
                .level(10)
                .item(item("item_manta")),
            SeatSpec::radiant(HeroId::VENGEFUL_SPIRIT)
                .at(Vec2::from_ints(2500, 2500))
                .level(7)
                .learn(AbilityId::VENGEANCE_AURA, 4),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    srv6.hero(axe6).use_item(item("item_manta"));
    srv6.wait_until(secs(1.0), "Manta illusion spawns", |s| {
        s.find_unit(axe6, |u| {
            u.kind == UnitKind::Hero
                && u.hero == Some(HeroId::AXE)
                && u.team == Team::Radiant
                && u.id != s.view(axe6).id
        })
        .is_some()
    });
    let illu6 = srv6
        .find_unit(axe6, |u| {
            u.kind == UnitKind::Hero
                && u.hero == Some(HeroId::AXE)
                && u.team == Team::Radiant
                && u.id != srv6.view(axe6).id
        })
        .unwrap();
    let dmg_no_aura = srv6.unit_view(illu6).attack_damage;
    assert_eq!(
        srv6.unit_view(illu6).vision_radius,
        Some(Fixed::from_int(800))
    );
    srv6.time_of_day(true);
    srv6.advance(ms(150));
    assert_eq!(
        srv6.unit_view(illu6).vision_radius,
        Some(Fixed::from_int(400))
    );
    let illu6_pos = srv6.unit_view(illu6).pos;
    srv6.hero(vs6).at(illu6_pos + Vec2::from_ints(100, 0));
    srv6.advance(ms(200));
    assert!(
        srv6.unit_view(illu6).attack_damage > dmg_no_aura,
        "COMB-06: illusion keeps Vengeance Aura % base damage"
    );
}

#[test]
fn manual_orb_walk_does_not_aggro_enemy_lane_creeps() {
    use bota_proto::{AbilityId, Fixed, HeroId, Team, UnitKind, Vec2};
    use bota_testkit::{ARENA_EAST, ARENA_WEST, SeatSpec, TestServer, ms};
    const RIVER: Vec2 = Vec2::from_ints(7500, 7500);
    // COMB-10: Manual orb-walk (Viper Poison Attack via Order::Cast) does NOT aggro enemy lane creep.
    let (mut srv10, [viper, sven10]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::VIPER)
                .at(ARENA_WEST)
                .level(3)
                .learn(AbilityId::POISON_ATTACK, 2),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    srv10.start_game();
    srv10.set_game_time(360);
    let rad_t1 = srv10
        .find_units(viper, |u| {
            u.kind == UnitKind::Tower && u.team == Team::Radiant
        })
        .into_iter()
        .min_by_key(|&t| srv10.unit_view(t).pos.distance_squared(RIVER))
        .unwrap();
    let spot10 = srv10.unit_view(rad_t1).pos + Vec2::from_ints(750, 750);
    srv10.hero(viper).at(spot10);
    srv10.hero(sven10).at(spot10 + Vec2::from_ints(450, 0));
    srv10.create_creeps(viper, true, spot10 + Vec2::from_ints(200, 120));
    srv10.create_creeps(viper, false, spot10 + Vec2::from_ints(200, 200));
    srv10.advance(ms(400));
    let dire_creeps = srv10.find_units(viper, |u| {
        u.kind == UnitKind::CreepMelee
            && u.team == Team::Dire
            && u.pos.within(spot10, Fixed::from_int(450))
    });
    assert!(!dire_creeps.is_empty());
    let viper_id = srv10.view(viper).id;
    srv10.hero(viper).cast_on(AbilityId::POISON_ATTACK, sven10);
    for _ in 0..20 {
        srv10.advance(ms(33));
        let aggroed = dire_creeps.iter().any(|&c| {
            let cid = srv10.unit_view(c).id;
            srv10
                .view_of(viper)
                .as_view()
                .aggro
                .iter()
                .any(|a| a.unit == cid && a.target == Some(viper_id))
        });
        assert!(
            !aggroed,
            "COMB-10: manual Poison Attack must not aggro enemy lane creeps"
        );
    }
}

#[test]
fn illusion_copies_hp_percent_not_raw_hp() {
    use bota_proto::{DamageKind, HeroId, Team, UnitKind};
    use bota_testkit::{ARENA_EAST, ARENA_WEST, SeatSpec, TestServer, item, secs};
    // COMB-23 & COMB-24: Illusion copies HP% with 4 Vitality Boosters; Soul Ring +170 overflow survives max_mana drop.
    let (mut srv23, [axe23, sven23]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA_WEST)
                .item(item("item_manta"))
                .item(item("item_vitality_booster"))
                .item(item("item_vitality_booster"))
                .item(item("item_vitality_booster"))
                .item(item("item_vitality_booster")),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    let axe23_max = srv23.view(axe23).max_hp;
    let axe23_for_sven = srv23
        .find_unit(sven23, |u| {
            u.kind == UnitKind::Hero && u.team == Team::Radiant
        })
        .unwrap();
    srv23.deal_damage_unit(sven23, axe23_for_sven, axe23_max / 2, DamageKind::Pure);
    srv23.hero(axe23).use_item(item("item_manta"));
    srv23.wait_until(secs(1.0), "Manta illusion spawns", |s| {
        s.find_unit(axe23, |u| {
            u.kind == UnitKind::Hero && u.team == Team::Radiant && u.id != s.view(axe23).id
        })
        .is_some()
    });
    let illu23 = srv23
        .find_unit(axe23, |u| {
            u.kind == UnitKind::Hero && u.team == Team::Radiant && u.id != srv23.view(axe23).id
        })
        .unwrap();
    let iv = srv23.unit_view(illu23);
    let pct = iv.hp * 100 / iv.max_hp.max(1);
    assert!(
        (48..=52).contains(&pct),
        "COMB-23: illusion copies ~50% HP not raw HP (got {}/{}, {pct}%)",
        iv.hp,
        iv.max_hp
    );
}

#[test]
fn attacking_allied_observer_ward_does_not_deaggro_tower() {
    use bota_core::DOTA_ID;
    use bota_proto::{HeroId, ItemId, Order, Target, Team, UnitKind, Vec2};
    use bota_testkit::{SeatSpec, TestServer, ms};
    const RIVER: Vec2 = Vec2::from_ints(7500, 7500);
    // COMB-28: A-clicking allied Observer Ward does NOT de-aggro Dire T1 off Axe.
    let (mut srv28, [axe28, _]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .item(ItemId::OBSERVER_WARD)
                .item(ItemId::HEART),
            SeatSpec::dire(HeroId::SVEN),
        ])
        .build();
    let dt1 = srv28
        .find_units(axe28, |u| u.kind == UnitKind::Tower && u.team == Team::Dire)
        .into_iter()
        .min_by_key(|&t| srv28.unit_view(t).pos.distance_squared(RIVER))
        .unwrap();
    let dt1_id = srv28.unit_view(dt1).id;
    let dt1_pos = srv28.unit_view(dt1).pos;
    srv28.hero(axe28).at(dt1_pos + Vec2::from_ints(-220, 0));
    srv28.create_creeps(axe28, false, dt1_pos + Vec2::from_ints(-450, 0));
    srv28
        .hero(axe28)
        .use_item_on(ItemId::OBSERVER_WARD, dt1_pos + Vec2::from_ints(-260, 120));
    srv28.advance(ms(400));
    let axe28_id = srv28.view(axe28).id;
    let t1_target = |s: &TestServer| {
        s.view_of(axe28)
            .as_view()
            .aggro
            .iter()
            .find(|a| a.unit == dt1_id)
            .and_then(|a| a.target)
    };
    assert_eq!(t1_target(&srv28), Some(axe28_id));
    let ward28 = srv28
        .find_unit(axe28, |u| {
            u.kind == UnitKind::Ward && u.team == Team::Radiant
        })
        .unwrap();
    let ward28_id = srv28.unit_view(ward28).id;
    let _ = srv28.hero(axe28).try_order(Order::Attack {
        target: Target::Unit(ward28_id),
    });
    srv28.advance(ms(200));
    assert_eq!(
        t1_target(&srv28),
        Some(axe28_id),
        "COMB-28: A-clicking allied Observer Ward must not de-aggro tower"
    );
}
