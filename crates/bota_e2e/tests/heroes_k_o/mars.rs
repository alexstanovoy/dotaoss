//! Mars (`npc_dota_hero_mars`) Dota 7.42a end-to-end tests.

use bota_proto::{
    AbilityId, DamageKind, DraftedKit, EffectId, EventKind, Fixed, HeroId, Inflictor, ItemId,
    SlotId, StatusFlags, TalentSlot, Target, Team, Vec2,
};
use bota_testkit::{
    ARENA_WEST, SeatSpec, TestServer, assert_duration_approx, assert_fixed_near, ms, secs,
};

#[test]
fn spear_of_mars_skewers_impales_on_arena_wall_bkb_and_talents() {
    let (mut s, [mars, foe]) =
        TestServer::arena_duel_held(HeroId::MARS, bota_proto::HeroId::PUDGE, 250);
    s.hero(mars)
        .level(18)
        .learn(AbilityId::MARS_SPEAR, 4)
        .learn(AbilityId::ARENA_OF_BLOOD, 3);
    s.hold_and_disarm_all(&[mars, foe], secs(40.0));

    let mars_pos = s.view(mars).pos;
    s.hero(mars)
        .cast_on(AbilityId::ARENA_OF_BLOOD, mars_pos)
        .until_cast();
    s.advance(secs(0.4));

    let foe_pos = s.view(foe).pos;
    let mark = s.checkpoint();
    s.hero(mars)
        .cast_on(AbilityId::MARS_SPEAR, foe_pos + Vec2::from_ints(500, 0))
        .until_cast();
    s.wait_for_effect(foe, EffectId::MARS_SPEAR_STUN, secs(1.2));
    s.advance(secs(0.2));

    let foe_id = s.entity_of(mars, foe).unwrap();
    let losses: Vec<(Option<Inflictor>, i32)> = s
        .events_for(mars)
        .since(mark)
        .raw()
        .iter()
        .filter_map(|e| match e.kind {
            EventKind::Damaged {
                target,
                amount,
                inflictor,
                ..
            } if target == foe_id => Some((inflictor, amount)),
            _ => None,
        })
        .collect();
    assert_eq!(
        losses,
        vec![
            (Some(Inflictor::Ability(AbilityId::MARS_SPEAR)), 238),
            (Some(Inflictor::Ability(AbilityId::ARENA_OF_BLOOD)), 190),
        ]
    );
    assert!(s.view(foe).is_stunned());

    // 7.42 BKB: magical damage hits (325 * 73% * 40% = 95), does NOT skewer or stun.
    let (mut s, [mars, foe]) =
        TestServer::arena_duel_held(HeroId::MARS, bota_proto::HeroId::PUDGE, 250);
    s.hero(mars).level(18).learn(AbilityId::MARS_SPEAR, 4);
    s.hold_and_disarm_all(&[mars, foe], secs(20.0));
    s.hero(foe).spell_immune(secs(5.0));
    let pos_bkb = s.view(foe).pos;
    let mark = s.checkpoint();
    s.hero(mars)
        .cast_on(AbilityId::MARS_SPEAR, pos_bkb + Vec2::from_ints(400, 0))
        .until_hit();
    assert_eq!(
        s.events_for(mars)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::MARS_SPEAR))
            .amounts(),
        vec![95]
    );
    assert!(!s.view(foe).has_effect(EffectId::MARS_SPEAR_IMPALE));
    assert!(!s.view(foe).has_effect(EffectId::MARS_SPEAR_STUN));
}

#[test]
fn spear_of_mars_shard_double_skewer_and_burning_trail() {
    let (mut s, [mars, foe, bkb_foe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::MARS)
                .at(ARENA_WEST)
                .level(15)
                .learn(AbilityId::MARS_SPEAR, 4)
                .shard(),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(220, 0)),
            SeatSpec::dire(HeroId::LION).at(ARENA_WEST + Vec2::from_ints(-1500, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[mars, foe, bkb_foe], secs(30.0));

    let mars_pos = s.view(mars).pos;
    let trail_spot = mars_pos + Vec2::from_ints(250, 140);
    let creep = s.spawn_demo_melee_creep(mars, Team::Dire, trail_spot);
    let foe_pos = s.view(foe).pos;

    let mark = s.checkpoint();
    s.hero(mars)
        .cast_on(AbilityId::MARS_SPEAR, foe_pos + Vec2::from_ints(500, 0))
        .until_cast();
    s.advance(secs(1.2));

    assert!(
        !s.view_of(mars).ground_zones.is_empty(),
        "Shard Spear must spawn burning trail ground zones"
    );
    let creep_losses = s
        .events_for(mars)
        .since(mark)
        .damaged_unit(creep.id())
        .amounts();
    assert_eq!(creep_losses[0], 325);
    assert!(creep_losses.len() > 1 && creep_losses[1..].iter().all(|&d| d == 20));
    let foe_losses = s.events_for(mars).since(mark).damaged(foe).amounts();
    assert_eq!(foe_losses[0], 238);
    assert!(foe_losses.len() > 1 && foe_losses[1..].iter().all(|&d| d == 15));
    assert!(s.unit_view(creep).has_effect(EffectId::MARS_SPEAR_BURN));

    // P0: Shard burning trail Magical damage hits BKB'd enemy (6/beat on L1 Lion), slow suppressed.
    s.hero(bkb_foe)
        .at(trail_spot)
        .hold()
        .spell_immune(secs(5.0));
    let ms_before = s.view(bkb_foe).move_speed;
    let bkb_mark = s.checkpoint();
    s.advance(secs(0.7));
    let trail_hits = s
        .events_for(mars)
        .since(bkb_mark)
        .damaged(bkb_foe)
        .amounts();
    assert!(
        !trail_hits.is_empty() && trail_hits.iter().all(|&d| d == 6),
        "Shard burning trail must damage BKB'd L1 Lion for 6/beat: {trail_hits:?}"
    );
    assert_eq!(s.view(bkb_foe).move_speed, ms_before);
}

#[test]
fn gods_rebuke_cone_crit_true_strike_knockback_slow_and_talents() {
    let (mut s, [mars, foe]) = TestServer::arena_duel_held(HeroId::MARS, HeroId::WINDRUNNER, 300);
    s.hero(mars).level(15).learn(AbilityId::GODS_REBUKE, 4);
    s.hero(foe).learn(AbilityId::WINDRUN, 1);
    s.hold_and_disarm_all(&[mars, foe], secs(30.0));

    // Windrun gives genuine 100% evasion to prove True Strike; stun so foe stays where knockback lands.
    s.hero(foe).cast(AbilityId::WINDRUN).until_cast();
    assert_eq!(s.view(foe).evasion, Fixed::ONE);
    s.hero(mars).stun(foe, secs(10.0));

    let behind = s.spawn_demo_melee_creep(mars, Team::Dire, ARENA_WEST - Vec2::from_ints(200, 0));
    let behind_hp = s.unit_view(behind).hp;
    let foe_pos_before = s.view(foe).pos;

    let mark = s.checkpoint();
    s.hero(mars)
        .cast_on(AbilityId::GODS_REBUKE, foe_pos_before)
        .until_cast();
    let cd_before = s
        .view(mars)
        .ability_cooldown_remaining(AbilityId::GODS_REBUKE);
    s.wait_until(secs(1.0), "Rebuke knockback finishes", |s| {
        s.view(foe).forced.is_none()
    });

    let hits = s.events_for(mars).since(mark).damaged(foe).amounts();
    assert_eq!(hits.len(), 1);
    assert!(
        hits[0] > 150,
        "L4 God's Rebuke must pierce 100% evasion with heavy crit, got {}",
        hits[0]
    );
    assert_eq!(s.unit_view(behind).hp, behind_hp);
    assert!(s.view(foe).has_effect(EffectId::MARS_GODS_REBUKE_SLOW));
    assert!(
        s.view(foe)
            .pos
            .within(foe_pos_before + Vec2::from_ints(150, 0), Fixed::from_int(2)),
        "God's Rebuke knocks enemy back 150u (got {:?} from {foe_pos_before:?})",
        s.view(foe).pos
    );

    // L15R (-1.5s God's Rebuke cooldown).
    s.hero(mars).talent(TalentSlot(3)).refresh_hero(true, true);
    let aim = s.view(foe).pos;
    s.hero(mars)
        .cast_on(AbilityId::GODS_REBUKE, aim)
        .until_cast();
    let cd_after = s
        .view(mars)
        .ability_cooldown_remaining(AbilityId::GODS_REBUKE);
    assert_duration_approx(
        cd_before.saturating_sub(cd_after),
        secs(1.5),
        ms(100),
        "L15R reduces God's Rebuke cooldown by 1.5s",
    );
}

#[test]
fn bulwark_directional_reduction_break_facing_lock_and_projectile_redirect() {
    let (mut s, [mars, foe]) =
        TestServer::arena_duel_held(HeroId::MARS, bota_proto::HeroId::PUDGE, 200);
    s.hero(mars).level(10).learn(AbilityId::BULWARK, 4);
    // Give Pudge heavy flat attack damage; disarm Mars so Mars never auto-turns toward Pudge.
    s.hero(foe).item(ItemId::RAPIER);
    s.hold_and_disarm_all(&[mars], secs(60.0));
    s.hold_all(&[foe]);

    // Front physical attack: 70% reduction at L4 Bulwark.
    let mark = s.checkpoint();
    s.hero(foe).attack(mars).until_hit();
    s.hero(foe).hold();
    let front_dmg = s.events_for(mars).since(mark).damaged(mars).total();

    // Turn Mars away and stun so Mars cannot auto-turn while Pudge swings (rear = 0% reduction).
    s.hero(mars)
        .face_toward(ARENA_WEST - Vec2::from_ints(400, 0))
        .hold();
    s.hero(foe).stun(mars, secs(3.0));
    let mark = s.checkpoint();
    s.hero(foe).attack(mars).until_hit();
    s.hero(foe).hold();
    let rear_dmg = s.events_for(mars).since(mark).damaged(mars).total();
    assert!(
        rear_dmg > front_dmg * 2 + 50,
        "L4 Bulwark must reduce front attack by 70% (front={front_dmg}, rear={rear_dmg})"
    );
    // Step foe out of melee range while Mars recovers from stun and heals before Break test.
    s.hero(foe).at(ARENA_WEST + Vec2::from_ints(300, 0)).hold();
    s.wait_for_status_end(mars, StatusFlags::STUNNED, secs(3.5));
    s.hero(mars)
        .refresh_hero(false, true)
        .face_toward(foe)
        .hold();
    s.apply_silver_edge_break(mars);
    s.hero(mars).hold();
    let mark = s.checkpoint();
    s.hero(foe).attack(mars).until_hit();
    s.hero(foe).hold();
    let broken_dmg = s.events_for(mars).since(mark).damaged(mars).total();
    assert!(
        broken_dmg > front_dmg * 2 + 50,
        "Break must disable Bulwark front reduction (broken={broken_dmg}, front={front_dmg})"
    );
    s.hero(foe).at(ARENA_WEST + Vec2::from_ints(300, 0)).hold();
    s.hero(mars).refresh_hero(false, true);

    // Active Bulwark toggle: disarms, slows by 18% (310 -> 254.2), locks facing while moving.
    s.wait_for_status_end(mars, StatusFlags::BROKEN, secs(5.0));
    s.hero(mars).face_toward(foe).hold();
    let facing_before = s.view(mars).facing;
    s.hero(mars).cast(AbilityId::BULWARK).until_cast();
    assert!(
        s.view(mars).is_disarmed(),
        "Active Bulwark must disarm Mars"
    );
    assert_fixed_near(
        s.view(mars).move_speed,
        Fixed::from_ratio(2542, 10),
        Fixed::from_ratio(1, 100),
        "Active Bulwark slows Mars by 18%",
    );
    s.hero(mars).move_to(ARENA_WEST - Vec2::from_ints(300, 0));
    s.advance(secs(0.35));
    assert_eq!(
        s.view(mars).facing,
        facing_before,
        "Active Bulwark must lock Mars facing while walking"
    );
}

#[test]
fn arena_of_blood_traps_spears_wall_blocks_projectiles_scepter_and_reset() {
    let (mut s, [mars, foe, sniper]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::MARS)
                .at(ARENA_WEST)
                .level(25)
                .learn(AbilityId::MARS_SPEAR, 1)
                .learn(AbilityId::ARENA_OF_BLOOD, 3)
                .scepter()
                .talent(TalentSlot(6)), // L25L: +180 Arena HP regen
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(150, 0)),
            SeatSpec::dire(HeroId::SNIPER)
                .at(ARENA_WEST + Vec2::from_ints(900, 0))
                .item(ItemId::RAPIER),
        ])
        .build();
    s.hold_and_disarm_all(&[mars, foe], secs(40.0));
    s.hold_all(&[sniper]);

    let center = s.view(foe).pos;
    s.hero(mars)
        .cast_on(AbilityId::ARENA_OF_BLOOD, center)
        .until_cast();
    s.advance(secs(0.4));
    assert!(
        s.view_of(mars)
            .ground_zones
            .iter()
            .any(|z| z.ability == AbilityId::ARENA_OF_BLOOD),
        "Arena of Blood ground zone active"
    );
    assert!(
        s.view(mars).has_effect(EffectId::MARS_ARENA_REGEN),
        "L25L grants Arena HP regen"
    );

    // Trapped foe trying to walk out stays trapped and gets speared (190 per hit).
    let mark = s.checkpoint();
    s.hero(foe).move_to(center + Vec2::from_ints(1200, 0));
    s.advance(secs(1.5));
    assert!(s.view(foe).pos.within(center, Fixed::from_int(550)));
    let spears = s
        .events_for(mars)
        .since(mark)
        .damaged(foe)
        .by(Inflictor::Ability(AbilityId::ARENA_OF_BLOOD))
        .amounts();
    assert!(!spears.is_empty() && spears.iter().all(|&d| d == 190));

    // Enemy ranged attack projectile crossing Arena wall is blocked.
    let proj_mark = s.checkpoint();
    s.hero(sniper).attack(mars);
    s.advance(secs(1.0));
    s.hero(sniper).hold();
    assert!(
        s.events_for(mars)
            .since(proj_mark)
            .damaged(mars)
            .amounts()
            .is_empty(),
        "Arena wall must block enemy ranged attack projectiles"
    );

    // Scepter kill inside Arena restores 35% max HP (847) & Mana (353) and grants kill buff.
    s.hero(mars).set_pools(10, 20);
    let mars_id = s.view(mars).id;
    assert_eq!(s.view(mars).max_hp, 2420);
    assert_eq!(s.view(mars).max_mana, 1011);
    let foe_hp = s.view(foe).hp;
    if foe_hp > 60 {
        s.hero(foe)
            .damage_on(foe, (foe_hp - 40) as u16, DamageKind::Pure);
    }
    let aim = s.view(foe).pos;
    let kill_mark = s.checkpoint();
    s.hero(mars)
        .cast_on(AbilityId::MARS_SPEAR, aim)
        .until_cast();
    s.wait_for_death(foe, secs(1.5));
    assert!(s.view(mars).has_effect(EffectId::MARS_ARENA_KILL_BUFF));
    let (hp_heal, mp_heal): (i32, i32) = s
        .events_for(mars)
        .since(kill_mark)
        .raw()
        .iter()
        .filter_map(|e| match e.kind {
            EventKind::Healed {
                target,
                amount,
                mana,
                ..
            } if target == mars_id => Some((amount, mana)),
            _ => None,
        })
        .fold((0, 0), |(h, m), (dh, dm)| (h + dh, m + dm));
    assert_eq!(hp_heal, 847, "Scepter kill restores 35% max HP");
    assert_eq!(mp_heal, 353, "Scepter kill restores 35% max Mana");

    s.hero(mars).reset_hero();
    assert!(
        !s.view_of(mars)
            .ground_zones
            .iter()
            .any(|z| z.ability == AbilityId::ARENA_OF_BLOOD),
        "ResetHero must clean up active Arenas"
    );
}

#[test]
fn dauntless_innate_regen_when_outnumbered_and_respects_break() {
    let (mut s, [mars, foe]) =
        TestServer::arena_duel_held(HeroId::MARS, bota_proto::HeroId::PUDGE, 300);
    s.hold_and_disarm_all(&[mars, foe], secs(30.0));
    let regen_1v1 = s.view(mars).hp_regen;

    let extra = s.spawn_created_hero(
        mars,
        HeroId::LION,
        true,
        ARENA_WEST + Vec2::from_ints(250, 100),
    );
    s.unit(extra).hold();
    s.wait_for_effect(mars, EffectId::MARS_DAUNTLESS, secs(0.5));
    assert_fixed_near(
        s.view(mars).hp_regen,
        regen_1v1 * Fixed::from_ratio(3, 2),
        Fixed::from_ratio(1, 50),
        "Dauntless adds 50% HP regen per extra enemy hero",
    );

    s.apply_silver_edge_break(mars);
    s.wait_for_effect_end(mars, EffectId::MARS_DAUNTLESS, secs(0.5));
}

#[test]
fn mars_ability_draft_on_non_mars_body() {
    let kits = [
        DraftedKit::new(
            SlotId(0),
            vec![
                AbilityId::GODS_REBUKE,
                AbilityId::BULWARK,
                AbilityId::MARS_SPEAR,
                AbilityId::ARENA_OF_BLOOD,
            ],
        ),
        DraftedKit::new(
            SlotId(1),
            vec![
                AbilityId::MEAT_HOOK,
                AbilityId::ROT,
                AbilityId::FLESH_HEAP,
                AbilityId::DISMEMBER,
            ],
        ),
    ];
    let (mut s, [sven, foe]) = TestServer::builder()
        .arena_defaults()
        .ability_draft(kits.to_vec())
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::GODS_REBUKE, 4),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(250, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[sven, foe], secs(20.0));

    let mark = s.checkpoint();
    let aim = s.view(foe).pos;
    s.hero(sven)
        .cast_on(AbilityId::GODS_REBUKE, aim)
        .until_cast();
    assert!(
        !s.events_for(sven)
            .since(mark)
            .damaged(foe)
            .amounts()
            .is_empty()
    );
    assert!(s.view(foe).has_effect(EffectId::MARS_GODS_REBUKE_SLOW));
}

#[test]
fn gods_rebuke_pushes_without_stunning() {
    let (mut s, [mars, foe]) =
        TestServer::arena_duel_held(HeroId::MARS, bota_proto::HeroId::PUDGE, 300);
    s.hero(mars).learn(AbilityId::GODS_REBUKE, 1);
    s.hold_and_disarm_all(&[mars, foe], secs(20.0));

    let at = s.view(foe).pos;
    s.hero(mars)
        .cast_on(AbilityId::GODS_REBUKE, at)
        .until_cast();
    s.wait_until(secs(0.5), "God's Rebuke push starts", |s| {
        s.view(foe).forced.is_some()
    });
    s.advance(secs(0.1));
    assert_ne!(s.view(foe).pos, at);
    assert!(!s.view(foe).is_stunned());
}

#[test]
fn spear_of_mars_pins_a_hero_short_of_the_trees_it_impales_on() {
    let (mut s, [mars, foe]) =
        TestServer::arena_duel_held(HeroId::MARS, bota_proto::HeroId::PUDGE, 250);
    s.hero(mars).level(18).learn(AbilityId::MARS_SPEAR, 4);
    s.hold_and_disarm_all(&[mars, foe], secs(30.0));

    let foe_pos = s.view(foe).pos;
    let tree = foe_pos + Vec2::from_ints(300, 0);
    for dy in [-100, 0, 100] {
        s.plant_tree(mars, tree + Vec2::from_ints(0, dy));
    }
    s.hero(mars).hold();

    s.hero(mars)
        .cast_on(AbilityId::MARS_SPEAR, tree)
        .until_cast();
    s.wait_for_effect(foe, EffectId::MARS_SPEAR_STUN, secs(1.2));
    let pinned = s.view(foe).pos;
    assert!(
        pinned.x < tree.x,
        "impaled hero must be pinned short of the trees ({pinned:?} vs {tree:?})"
    );
}

#[test]
fn arena_of_blood_lets_a_glimpse_teleport_carry_its_prisoner_out() {
    let (mut s, [mars, foe, disruptor]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::MARS)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::ARENA_OF_BLOOD, 3),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(1400, 0)),
            SeatSpec::radiant(HeroId::DISRUPTOR)
                .at(ARENA_WEST + Vec2::from_ints(0, 300))
                .level(18)
                .learn(AbilityId::GLIMPSE, 4),
        ])
        .build();
    s.hold_and_disarm_all(&[mars, foe, disruptor], secs(30.0));

    let outside = s.view(foe).pos;
    let inside = ARENA_WEST + Vec2::from_ints(200, 0);
    s.advance(secs(5.0));
    s.hero(foe).at(inside).hold();

    s.hero(mars)
        .cast_on(AbilityId::ARENA_OF_BLOOD, inside)
        .until_cast();
    s.advance(secs(0.4));

    s.hero(disruptor)
        .cast_on(AbilityId::GLIMPSE, foe)
        .until_cast();
    s.wait_until(secs(3.0), "Glimpse teleports foe outside", |s| {
        s.view(foe).pos.within(outside, Fixed::from_int(30))
    });
    s.advance(secs(1.0));
    assert!(
        s.view_of(mars)
            .ground_zones
            .iter()
            .any(|z| z.ability == AbilityId::ARENA_OF_BLOOD),
        "arena still stands"
    );
    assert!(
        !s.view(foe).pos.within(inside, Fixed::from_int(550)),
        "teleport out of Arena must not be pulled back"
    );
}

#[test]
fn arena_of_blood_lets_a_blink_out_and_holds_a_blink_in() {
    let (mut s, [mars, foe]) =
        TestServer::arena_duel_held(HeroId::MARS, bota_proto::HeroId::PUDGE, 200);
    s.hero(mars).level(18).learn(AbilityId::ARENA_OF_BLOOD, 3);
    s.hero(foe).item(ItemId::BLINK_DAGGER);
    s.hold_and_disarm_all(&[mars, foe], secs(30.0));

    let center = s.view(foe).pos;
    let out = center + Vec2::from_ints(1000, 0);
    s.hero(mars)
        .cast_on(AbilityId::ARENA_OF_BLOOD, center)
        .until_cast();
    s.advance(secs(0.4));

    s.hero(foe)
        .use_item_on(ItemId::BLINK_DAGGER, out)
        .until_completed();
    s.advance(secs(0.7));
    assert!(
        !s.view(foe).pos.within(center, Fixed::from_int(550)),
        "blink out of Arena must not be pulled back"
    );

    s.hero(foe).refresh_hero(true, false);
    s.hero(foe)
        .use_item_on(ItemId::BLINK_DAGGER, center)
        .until_completed();
    s.hero(foe).move_to(out);
    s.advance(secs(1.0));
    assert!(
        s.view(foe).pos.within(center, Fixed::from_int(550)),
        "blink into Arena must be held by it"
    );
}

#[test]
fn bulwark_point_target_faces_aim_and_grants_phased_movement() {
    let (mut s, [mars, foe]) =
        TestServer::arena_duel_held(HeroId::MARS, bota_proto::HeroId::PUDGE, 400);
    s.hero(mars).level(7).learn(AbilityId::BULWARK, 4);
    s.hold_and_disarm_all(&[mars, foe], secs(20.0));

    let mars_pos = s.view(mars).pos;
    let aim_north = mars_pos + Vec2::from_ints(0, 300);
    let expected_facing = bota_core::facing_towards(mars_pos, aim_north);

    s.hero(mars)
        .cast_on(AbilityId::BULWARK, Target::Pos(aim_north))
        .until_cast();
    assert!(s.view(mars).is_disarmed());
    assert!(s.view(mars).is_phased());
    assert_eq!(s.view(mars).facing, expected_facing);
}

#[test]
fn mars_arena_spear_knockback_persists_after_contact() {
    use bota_proto::AbilityId;
    use bota_proto::EntityId;
    use bota_proto::EventKind;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::TestServer;
    use bota_testkit::secs;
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

    let (mut s, [mars, axe]) = TestServer::arena_duel_at(HeroId::MARS, HeroId::AXE, 1200);
    s.hero(mars)
        .level(6)
        .skills(&[(AbilityId::ARENA_OF_BLOOD, 1)])
        .at(ARENA_WEST)
        .stop();
    let center = s.view(mars).pos;
    s.hero(axe)
        .at(center + Vec2::from_ints(490, 120))
        .disarm_self(secs(10.0))
        .stop();
    let axe_id = s.entity_of(mars, axe).unwrap();
    let mark = s.checkpoint();
    s.hero(mars)
        .cast_on(AbilityId::ARENA_OF_BLOOD, center)
        .until_cast();
    s.wait_until(secs(1.0), "Arena spear hits Axe", |s| {
        has_ability_damage(s, mars, mark, AbilityId::ARENA_OF_BLOOD, axe_id)
    });
    assert!(
        s.view(axe)
            .forced
            .is_some_and(|m| m.ability == AbilityId::ARENA_OF_BLOOD)
    );
}

#[test]
fn mars_dauntless_keeps_the_same_regen_when_an_allied_hero_arrives() {
    use bota_proto::EffectId;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_EAST;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [mars, ally, _sven, _lion]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::MARS).at(ARENA_WEST),
            SeatSpec::radiant(HeroId::AXE).at(Vec2::from_ints(6500, 5000)),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
            SeatSpec::dire(HeroId::LION).at(Vec2::from_ints(8500, 5000)),
        ])
        .build();
    s.advance(secs(0.15));
    assert!(s.view(mars).has_effect(EffectId::MARS_DAUNTLESS));
    let without_ally = s.view(mars).hp_regen;
    s.hero(ally).at(Vec2::from_ints(7750, 5000));
    s.advance(secs(0.15));
    let with_ally = s.view(mars).hp_regen;
    assert!((with_ally - without_ally).abs() <= Fixed::from_ratio(1, 100));
}

#[test]
fn mars_spear_of_mars_impales_spirit_bear() {
    use bota_proto::AbilityId as Ab;
    use bota_proto::EffectId as Ef;
    use bota_proto::HeroId;
    use bota_proto::UnitKind;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    use bota_testkit::secs;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    let (mut s, [mars, ld]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::MARS)
                .at(ARENA)
                .learn(Ab::MARS_SPEAR, 1),
            SeatSpec::dire(HeroId::LONE_DRUID).at(arena_east(300)),
        ])
        .build();
    s.hero(ld).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.require_unit(ld, |u| u.kind == UnitKind::CreepHero);
    let bear_pos = s.unit_view(bear).pos;
    s.hero(ld).at(ARENA + Vec2::from_ints(0, 800)).stop();
    let dir = Vec2::from_ints(
        bear_pos.x.to_int() - ARENA.x.to_int(),
        bear_pos.y.to_int() - ARENA.y.to_int(),
    );
    let tree_spot = Vec2::from_ints(
        bear_pos.x.to_int() + dir.x.to_int() / 2,
        bear_pos.y.to_int() + dir.y.to_int() / 2,
    );
    s.hero(mars).at(bear_pos);
    s.plant_tree(mars, tree_spot);
    s.hero(mars).at(ARENA).stop();
    s.unit(bear).stop();
    s.advance(ms(150));

    let hp0 = s.unit_view(bear).hp;
    let bpos = s.unit_view(bear).pos;
    s.hero(mars).cast_on(Ab::MARS_SPEAR, bpos).until_cast();
    s.wait_until(secs(1.5), "Spear impales Spirit Bear", |s| {
        s.unit_view(bear).has_effect(Ef::MARS_SPEAR_STUN)
    });
    assert!(s.unit_view(bear).hp < hp0, "Spear damages Spirit Bear");
}

#[test]
fn mars_spear_stun_reveals_invisible_targets() {
    use bota_proto::AbilityId as Ab;
    use bota_proto::EffectId as Ef;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::ms;
    use bota_testkit::secs;
    const MID_OPEN: Vec2 = Vec2::from_ints(9000, 9000);

    let (mut s, [mars, bh]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(false)
        .seats([
            SeatSpec::radiant(HeroId::MARS)
                .at(MID_OPEN + Vec2::from_ints(200, 0))
                .learn(Ab::MARS_SPEAR, 1),
            SeatSpec::dire(HeroId::BOUNTY_HUNTER)
                .at(MID_OPEN + Vec2::from_ints(200, 0))
                .learn(Ab::SHADOW_WALK, 1),
        ])
        .build();
    s.plant_tree(mars, MID_OPEN + Vec2::from_ints(360, 0));
    s.hero(mars).at(MID_OPEN + Vec2::from_ints(-700, 0)).stop();
    s.hero(bh).at(MID_OPEN + Vec2::from_ints(200, 0)).stop();
    s.hero(bh).cast(Ab::SHADOW_WALK).until_cast();
    s.wait_until(secs(2.0), "BH invisible", |s| s.view(bh).is_invisible());
    s.hero(mars).at(MID_OPEN).stop();
    s.advance(ms(100));
    assert!(
        s.view_of(mars)
            .units()
            .all(|u| u.hero != Some(HeroId::BOUNTY_HUNTER)),
        "invisible BH hidden before Spear"
    );
    s.hero(mars)
        .cast_on(Ab::MARS_SPEAR, MID_OPEN + Vec2::from_ints(400, 0))
        .until_cast();
    s.wait_until(secs(1.5), "invisible BH impaled by Spear", |s| {
        s.view(bh).has_effect(Ef::MARS_SPEAR_STUN)
    });
    assert!(
        s.view_of(mars)
            .units()
            .any(|u| u.hero == Some(HeroId::BOUNTY_HUNTER)),
        "Spear impale stun reveals invisible victim"
    );
}

#[test]
fn mars_shard_spear_trail_does_not_stack_and_lingers_dot() {
    use bota_proto::AbilityId as Ab;
    use bota_proto::EffectId as Ef;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::secs;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    let (mut s, [mars, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::MARS)
                .at(ARENA)
                .learn(Ab::MARS_SPEAR, 1)
                .shard(),
            SeatSpec::dire(HeroId::AXE).at(ARENA + Vec2::from_ints(300, 160)),
        ])
        .build();
    s.hero(mars).stop();
    s.hero(axe).stop();
    s.hero(mars)
        .cast_on(Ab::MARS_SPEAR, arena_east(900))
        .until_cast();
    s.wait_until(secs(1.0), "Axe burned by Shard trail", |s| {
        s.view(axe).has_effect(Ef::MARS_SPEAR_BURN)
    });
    assert!(!s.view(axe).has_effect(Ef::MARS_SPEAR_IMPALE));

    s.hero(axe).at(ARENA + Vec2::from_ints(300, 550)).stop();
    let m0 = s.checkpoint();
    s.advance(secs(2.2));
    let pulses = s
        .events_for(axe)
        .since(m0)
        .damaged(axe)
        .by(Inflictor::Ability(Ab::MARS_SPEAR))
        .count();
    assert_eq!(pulses, 4, "Shard trail lingers for exact 2.0s (4 pulses)");
    assert!(!s.view(axe).has_effect(Ef::MARS_SPEAR_BURN));
}

#[test]
fn mars_bulwark_active_does_not_redirect_attacks_at_allies_in_front() {
    use bota_proto::AbilityId as Ab;
    use bota_proto::EffectId as Ef;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    use bota_testkit::secs;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    let (mut s, [mars, axe, drow]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::MARS)
                .at(ARENA)
                .learn(Ab::BULWARK, 1),
            SeatSpec::radiant(HeroId::AXE).at(arena_east(300)),
            SeatSpec::dire(HeroId::DROW_RANGER).at(arena_east(650)),
        ])
        .build();
    s.hero(mars).move_to(arena_east(50));
    s.advance(ms(350));
    s.hero(mars).stop();
    s.hero(mars)
        .cast(Ab::BULWARK)
        .until_effect(mars, Ef::MARS_BULWARK_ACTIVE);
    let axe_hp0 = s.view(axe).hp;
    let mars_hp0 = s.view(mars).hp;
    s.hero(drow).attack(axe);
    s.advance(secs(3.0));
    assert_eq!(
        s.view(mars).hp,
        mars_hp0,
        "Bulwark must not redirect projectiles at ally 300u in front"
    );
    assert!(s.view(axe).hp < axe_hp0, "Drow hits allied Axe in front");
}

/// H2-120: Mars `Dauntless` (innate) must NOT feedback-explode with HP regen amplification (SnY + Heart)
/// (live Dota 7.42a confirmed: bounded at `215.664` with SnY+Heart+5 enemies).
#[test]
fn mars_dauntless_hp_regen_does_not_explode_with_regen_amp() {
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [mars, _axe, _sven, _lion]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .level(15)
            .items([ItemId::SANGE_AND_YASHA, ItemId::HEART]),
        Seat::dire(HeroId::AXE).east(150),
        Seat::dire(HeroId::SVEN).offset(0, 150),
        Seat::dire(HeroId::LION).east(-150),
    ])
    .immortal_heroes(true)
    .build();

    s.advance(secs(0.7));
    assert!(
        s.view(mars).hp_regen < Fixed::from_int(250),
        "Mars Dauntless + SnY + Heart HP regen exploded to {:?}/s (H2-120)",
        s.view(mars).hp_regen
    );
}
