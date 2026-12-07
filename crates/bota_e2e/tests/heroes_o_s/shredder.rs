//! Timbersaw (`npc_dota_hero_shredder`) Dota 7.42 behavioral E2E tests.

use bota_proto::{
    AbilityId as Ab, ControlKind, DamageKind, DraftedKit, EffectId as Ef, EventKind, Fixed, HeroId,
    Inflictor, Order, SlotId, StatusFlags, Team, UnitKind, Vec2,
};
use bota_testkit::{ScenarioBuilder, SeatHandle, SeatSpec, TestServer, ms, secs};

const HOME: Vec2 = Vec2::from_ints(8000, 5200);

fn plant_tree(s: &mut TestServer, seat: SeatHandle, pos: Vec2) {
    s.hero(seat)
        .item("item_branches")
        .use_item_on("item_branches", pos)
        .until_cast();
}

#[test]
fn shredder_l1_stats_exposure_therapy_break_and_l20_health_talent() {
    let (mut s, [ts, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SHREDDER).at(HOME),
            SeatSpec::dire(HeroId::PUDGE).at(HOME + Vec2::from_ints(500, 0)),
        ])
        .build();
    let v = s.view(ts);
    assert_eq!(v.attributes.strength, Fixed::from_int(23));
    assert_eq!(v.attributes.agility, Fixed::from_int(13));
    assert_eq!(v.attributes.intelligence, Fixed::from_int(24));
    assert_eq!(v.move_speed, Fixed::from_int(280));
    assert_eq!(v.attack_range, Fixed::from_int(150));

    // Exposure Therapy restores mana when Timbersaw fells a tree (4.5 mana at L1), respects Break,
    // and L20R talent also heals 12 HP per tree felled.
    s.hero(ts).learn(Ab::WHIRLING_DEATH, 1);
    s.hero(ts).set_pools(100, 40);
    plant_tree(&mut s, ts, HOME + Vec2::from_ints(120, 0));
    let mp0 = s.view(ts).mana;
    let cost = s.view(ts).ability(Ab::WHIRLING_DEATH).mana_cost.unwrap();
    s.hero(ts).cast(Ab::WHIRLING_DEATH).until_cast();
    let mp1 = s.view(ts).mana;
    assert!(
        mp1 >= mp0 - cost + 4,
        "Exposure Therapy restores ~4.5 mana at L1 when tree felled (mp0={mp0}, cost={cost}, mp1={mp1})"
    );

    // While broken, felling a tree via Quelling Blade restores 0 extra mana.
    let _ = foe;
    s.hero(ts).item("item_quelling_blade").set_pools(100, 40);
    plant_tree(&mut s, ts, HOME + Vec2::from_ints(120, 0));
    s.apply_pure_break(ts);
    let mp_brk0 = s.view(ts).mana;
    s.hero(ts)
        .use_item_on("item_quelling_blade", HOME + Vec2::from_ints(120, 0))
        .until_cast();
    let mp_brk1 = s.view(ts).mana;
    assert!(
        mp_brk1 - mp_brk0 < 2,
        "Break suppresses Exposure Therapy mana restore (delta={})",
        mp_brk1 - mp_brk0
    );

    // After Break expires, L20R talent heals >= 12 HP per tree destroyed.
    s.wait_for_status_end(ts, StatusFlags::BROKEN, secs(5.0));
    s.hero(ts)
        .level(20)
        .talent("special_bonus_unique_timbersaw_exposure_therapy_health")
        .refresh_hero(true, true)
        .set_pools(40, 50);
    plant_tree(&mut s, ts, HOME + Vec2::from_ints(120, 0));
    let hp0 = s.view(ts).hp;
    s.hero(ts)
        .use_item_on("item_quelling_blade", HOME + Vec2::from_ints(120, 0))
        .until_cast();
    assert!(
        s.view(ts).hp >= hp0 + 12,
        "L20R Exposure Therapy heals >= 12 HP per tree felled"
    );
}

#[test]
fn whirling_death_destroys_trees_pure_damage_primary_stat_loss_and_basic_dispel() {
    let open = Vec2::from_ints(9000, 9000);
    let (mut s, [ts, foe, abaddon]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SHREDDER)
                .at(open)
                .level(7)
                .learn(Ab::WHIRLING_DEATH, 4),
            SeatSpec::dire(HeroId::PUDGE)
                .at(open + Vec2::from_ints(200, 0))
                .level(10)
                .item("item_lotus_orb"),
            SeatSpec::dire(HeroId::ABADDON)
                .at(open + Vec2::from_ints(350, 0))
                .level(3)
                .learn(Ab::APHOTIC_SHIELD, 1),
        ])
        .build();
    for seat in [ts, foe, abaddon] {
        s.hero(seat).control(seat, ControlKind::Disarm, secs(15.0));
    }
    plant_tree(&mut s, ts, open + Vec2::from_ints(100, 0));
    plant_tree(&mut s, ts, open + Vec2::from_ints(-100, 0));
    let str0 = s.view(foe).attributes.strength;
    let m0 = s.checkpoint();
    s.hero(ts).cast(Ab::WHIRLING_DEATH).until_cast();
    s.advance(ms(100));
    let hits = s
        .events_for(foe)
        .since(m0)
        .damaged(foe)
        .by(Inflictor::Ability(Ab::WHIRLING_DEATH))
        .kind(DamageKind::Pure)
        .amounts();
    assert_eq!(hits, [296], "L4 base 240 + 2 * 28 = 296 Pure damage");
    assert!(s.view(foe).has_effect(Ef::WHIRLING_DEATH_DEBUFF));
    assert!(s.view(foe).attributes.strength < str0);

    // Basic dispel (Lotus Orb) removes Whirling Death debuff.
    s.hero(foe).use_item_on("item_lotus_orb", foe).until_cast();
    s.advance(ms(50));
    assert!(!s.view(foe).has_effect(Ef::WHIRLING_DEATH_DEBUFF));
}

#[test]
fn timber_chain_latches_pulls_damages_stun_interrupts_locks_walk_recast_miss_and_unseen_unit() {
    let (mut s, [ts, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SHREDDER)
                .at(HOME)
                .level(7)
                .learn(Ab::TIMBER_CHAIN, 4),
            SeatSpec::dire(HeroId::PUDGE)
                .at(HOME + Vec2::from_ints(300, 0))
                .level(15),
        ])
        .build();
    s.hero(ts).control(ts, ControlKind::Disarm, secs(20.0));
    s.hero(foe).control(foe, ControlKind::Disarm, secs(20.0));

    let tree_pos = HOME + Vec2::from_ints(1150, 0);
    s.hero(ts).at(HOME + Vec2::from_ints(1050, 0));
    plant_tree(&mut s, ts, tree_pos);
    s.hero(ts).at(HOME);
    s.advance(ms(50));

    let m0 = s.checkpoint();
    s.hero(ts).cast_on(Ab::TIMBER_CHAIN, tree_pos).until_cast();
    s.wait_until(
        secs(2.0),
        "L4 Timber Chain reaches 1150u and pulls Timbersaw",
        |s| {
            s.view(ts).pos.x.to_int() > HOME.x.to_int() + 900
                && !s.view(ts).has_effect(Ef::TIMBER_CHAIN)
        },
    );
    let hits = s
        .events_for(foe)
        .since(m0)
        .damaged(foe)
        .by(Inflictor::Ability(Ab::TIMBER_CHAIN))
        .kind(DamageKind::Pure)
        .amounts();
    assert_eq!(hits, [225], "L4 Timber Chain deals 225 Pure");

    // Stun interrupts an active pull.
    let tree2 = HOME + Vec2::from_ints(900, 0);
    s.hero(ts).at(HOME + Vec2::from_ints(800, 0));
    plant_tree(&mut s, ts, tree2);
    s.hero(ts).at(HOME).refresh_hero(true, true);
    s.hero(ts).cast_on(Ab::TIMBER_CHAIN, tree2).until_cast();
    s.wait_until(secs(1.0), "Timber Chain latches", |s| {
        s.view(ts).has_effect(Ef::TIMBER_CHAIN)
    });
    s.hero(foe).stun(ts, secs(1.0));
    s.advance(ms(100));
    assert!(
        !s.view(ts).has_effect(Ef::TIMBER_CHAIN),
        "Stun interrupts active Timber Chain pull"
    );

    // MoveDirection locked during pull, resumes after pull ends.
    s.advance(secs(1.1));
    s.hero(ts).at(HOME).refresh_hero(true, true);
    s.hero(ts).cast_on(Ab::TIMBER_CHAIN, tree2).until_cast();
    s.wait_until(secs(1.0), "Timber Chain latches again", |s| {
        s.view(ts).has_effect(Ef::TIMBER_CHAIN)
    });
    let before = s.view(ts).pos;
    let north = before + Vec2::from_ints(0, 400);
    s.hero(ts).order(Order::MoveDirection { toward: north });
    s.advance(ms(60));
    assert!(s.view(ts).pos.x > before.x);
    assert_eq!(s.view(ts).pos.y, before.y, "walking locked during pull");
    s.wait_until(secs(2.0), "pull finishes and walk resumes north", |s| {
        !s.view(ts).has_effect(Ef::TIMBER_CHAIN) && s.view(ts).pos.y > before.y
    });

    // Recasting a miss mid-pull clears old pull modifier.
    let tree3 = HOME + Vec2::from_ints(900, 0);
    s.hero(ts).at(HOME + Vec2::from_ints(800, 0));
    plant_tree(&mut s, ts, tree3);
    s.hero(ts).at(HOME).refresh_hero(true, true);
    s.hero(ts).cast_on(Ab::TIMBER_CHAIN, tree3).until_cast();
    s.wait_until(secs(1.0), "pull latches before miss recast", |s| {
        s.view(ts).has_effect(Ef::TIMBER_CHAIN)
    });
    s.hero(ts).refresh_hero(true, true);
    s.hero(ts)
        .cast_on(Ab::TIMBER_CHAIN, HOME + Vec2::from_ints(0, 900))
        .until_cast();
    assert!(!s.view(ts).has_effect(Ef::TIMBER_CHAIN));
    s.advance(secs(1.2));
    assert!(!s.view(ts).has_effect(Ef::TIMBER_CHAIN));

    // Timber Chain aimed at an unseen enemy unit is refused in fog mode, allowed when visible.
    let (mut sf, [tsf, foef]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(false)
        .seats([
            SeatSpec::radiant(HeroId::SHREDDER)
                .at(HOME)
                .level(7)
                .learn(Ab::TIMBER_CHAIN, 4),
            SeatSpec::dire(HeroId::RIKI)
                .at(HOME + Vec2::from_ints(300, 0))
                .level(6)
                .learn(Ab::CLOAK_AND_DAGGER, 3),
        ])
        .build();
    let foe_id_for_ts = sf
        .view_of(tsf)
        .units()
        .find(|u| u.hero == Some(HeroId::RIKI))
        .expect("visible Riki")
        .id;
    sf.wait_until(secs(4.0), "Riki fades invisible", |s| {
        s.view(foef).is_invisible()
    });
    sf.hero(tsf)
        .try_cast_on(Ab::TIMBER_CHAIN, foe_id_for_ts)
        .expect_any_rejected();
    sf.apply_pure_break(foef);
    sf.advance(ms(100));
    let foef_pos = sf.view(foef).pos;
    sf.hero(tsf)
        .cast_on(Ab::TIMBER_CHAIN, foef_pos)
        .until_cast();
}

#[test]
fn reactive_armor_stacks_misses_scepter_bomb_and_bkb_hero_count() {
    let (mut s, [ts, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SHREDDER)
                .at(HOME)
                .level(10)
                .learn(Ab::REACTIVE_ARMOR, 4)
                .item("item_butterfly"),
            SeatSpec::dire(HeroId::PUDGE)
                .at(HOME + Vec2::from_ints(150, 0))
                .level(18),
        ])
        .build();
    s.hero(ts).control(ts, ControlKind::Disarm, secs(20.0));
    s.hero(ts)
        .try_cast(Ab::REACTIVE_ARMOR)
        .expect_any_rejected();

    let armor0 = s.view(ts).armor;
    let m_atk = s.checkpoint();
    s.hero(foe).attack(ts);
    s.wait_until(
        secs(5.0),
        "enemy attack or miss grants 4 Reactive Armor stacks",
        |s| {
            s.view(ts)
                .effect_stacks(Ef::REACTIVE_ARMOR_STACK)
                .unwrap_or(0)
                >= 4
        },
    );
    s.wait_until(
        secs(12.0),
        "Butterfly causes a Missed event that still stacks Reactive Armor",
        |s| {
            s.events_for(ts)
                .since(m_atk)
                .all()
                .any(|ev| matches!(ev.kind, EventKind::Missed { .. }))
        },
    );
    s.hero(foe).stop();
    assert!(s.view(ts).armor >= armor0 + Fixed::from_ratio(28, 10));

    // Scepter Reactive Armor bomb explodes for 200 base + unspent shield (or base 200 when broken early).
    for break_early in [false, true] {
        let (mut sb, [tsb, foeb]) = ScenarioBuilder::new()
            .arena_defaults()
            .all_vision(true)
            .seats([
                SeatSpec::radiant(HeroId::SHREDDER)
                    .at(HOME)
                    .level(10)
                    .learn(Ab::REACTIVE_ARMOR, 4)
                    .scepter(),
                SeatSpec::dire(HeroId::PUDGE)
                    .at(HOME + Vec2::from_ints(375, 0))
                    .level(18),
            ])
            .build();
        sb.hero(tsb).control(tsb, ControlKind::Disarm, secs(15.0));
        sb.hero(foeb).control(foeb, ControlKind::Disarm, secs(15.0));
        let m_bomb = sb.checkpoint();
        sb.hero(tsb)
            .cast(Ab::REACTIVE_ARMOR)
            .until_effect(tsb, Ef::REACTIVE_ARMOR_BOMB);
        if break_early {
            sb.hero(tsb).damage(160, DamageKind::Pure);
            sb.wait_until(secs(1.0), "early broken bomb explodes", |s| {
                !s.view(tsb).has_effect(Ef::REACTIVE_ARMOR_BOMB)
            });
        } else {
            sb.wait_until(secs(9.0), "full bomb expires and explodes", |s| {
                !s.view(tsb).has_effect(Ef::REACTIVE_ARMOR_BOMB)
            });
        }
        let dmg = sb
            .events_for(foeb)
            .since(m_bomb)
            .damaged(foeb)
            .by(Inflictor::Ability(Ab::REACTIVE_ARMOR))
            .amounts();
        let expected = if break_early { 139 } else { 692 };
        assert_eq!(dmg, [expected], "bomb damage (break_early={break_early})");
    }

    // BKB hero still charges Scepter bomb shield (+100/s) and takes mitigated magical damage on break.
    let (mut sk, [tsk, foek]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SHREDDER)
                .at(HOME)
                .level(10)
                .learn(Ab::REACTIVE_ARMOR, 1)
                .talent("special_bonus_unique_timbersaw_reactive_armor_regen_per_stack")
                .scepter(),
            SeatSpec::dire(HeroId::PUDGE)
                .at(HOME + Vec2::from_ints(375, 0))
                .level(1)
                .item("item_black_king_bar"),
        ])
        .build();
    sk.hero(tsk).control(tsk, ControlKind::Disarm, secs(10.0));
    sk.hero(foek).control(foek, ControlKind::Disarm, secs(10.0));
    sk.hero(foek).use_item("item_black_king_bar").until_cast();
    let m_bkb = sk.checkpoint();
    sk.hero(tsk)
        .cast(Ab::REACTIVE_ARMOR)
        .until_effect(tsk, Ef::REACTIVE_ARMOR_BOMB);
    sk.advance(secs(1.05));
    sk.hero(tsk).damage(350, DamageKind::Pure);
    sk.wait_until(secs(1.0), "BKB bomb breaks and hits BKB foe", |s| {
        !s.view(tsk).has_effect(Ef::REACTIVE_ARMOR_BOMB)
    });
    let bkb_dmg = sk
        .events_for(foek)
        .since(m_bkb)
        .damaged(foek)
        .by(Inflictor::Ability(Ab::REACTIVE_ARMOR))
        .amounts();
    assert_eq!(
        bkb_dmg,
        [59],
        "200 base bomb damage through 27% MR + 60% BKB = 59"
    );
}

#[test]
fn flamethrower_cone_buildings_status_resist_chakram_dormant_bkb_fog_and_draft_bar() {
    let (mut s, [ts, foe, behind]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SHREDDER)
                .at(HOME)
                .level(18)
                .learn(Ab::WHIRLING_DEATH, 4)
                .learn(Ab::TIMBER_CHAIN, 4)
                .learn(Ab::REACTIVE_ARMOR, 4)
                .learn(Ab::CHAKRAM, 3)
                .shard(),
            SeatSpec::dire(HeroId::PUDGE)
                .at(HOME)
                .level(15)
                .item("item_sange"),
            SeatSpec::dire(HeroId::LION).at(HOME).level(15),
        ])
        .build();
    let (tower_id, tower_pos) = s
        .view_of(ts)
        .units()
        .filter(|u| u.team == Team::Dire && u.kind == UnitKind::Tower)
        .min_by_key(|u| u.pos.distance_squared(HOME))
        .map(|u| (u.id, u.pos))
        .expect("Dire tower");
    let ts_pos = tower_pos + Vec2::from_ints(-320, 0);
    s.hero(ts)
        .at(ts_pos)
        .invulnerable(true)
        .control(ts, ControlKind::Disarm, secs(15.0));
    s.hero(foe)
        .at(ts_pos + Vec2::from_ints(175, 0))
        .control(foe, ControlKind::Disarm, secs(15.0));
    s.hero(behind).at(ts_pos + Vec2::from_ints(-60, 0)).control(
        behind,
        ControlKind::Disarm,
        secs(15.0),
    );
    s.hero(ts).move_to(ts_pos + Vec2::from_ints(20, 0));
    s.advance(ms(150));
    s.hero(ts).at(ts_pos).stop();

    let m_ft = s.checkpoint();
    let tower_hp0 = s.view_of(ts).unit(tower_id).expect("tower").hp;
    s.hero(ts)
        .cast(Ab::FLAMETHROWER)
        .until_effect(ts, Ef::FLAMETHROWER);
    s.advance(secs(1.0));
    assert!(s.view(foe).has_effect(Ef::FLAMETHROWER_DAMAGE));
    assert!(
        !s.view(behind).has_effect(Ef::FLAMETHROWER_DAMAGE),
        "cone misses enemy behind"
    );
    assert!(
        s.view_of(ts).unit(tower_id).expect("tower").hp < tower_hp0,
        "Flamethrower damages enemy buildings"
    );
    assert!(
        s.events_for(ts)
            .since(m_ft)
            .damaged_unit(tower_id)
            .by(Inflictor::Ability(Ab::FLAMETHROWER))
            .any()
    );

    // Chakram disarms Timbersaw, slows damaged enemy, skips full-HP slow, Return Chakram clears disarm, ResetHero tears down.
    s.wait_until(
        secs(10.0),
        "Flamethrower debuff expires before Chakram slow check",
        |s| !s.view(foe).has_effect(Ef::FLAMETHROWER_DAMAGE),
    );
    let foe_pos = s.view(foe).pos;
    s.hero(ts).cast_on(Ab::CHAKRAM, foe_pos).until_cast();
    assert!(s.view(ts).has_effect(Ef::CHAKRAM_DISARM));
    assert!(s.view(ts).has_status(StatusFlags::DISARMED));
    s.advance(secs(0.6));
    assert!(s.view(foe).has_effect(Ef::CHAKRAM_DEBUFF));
    s.hero(foe).set_pools(100, 100);
    s.advance(ms(150));
    assert_eq!(
        s.view(foe).move_speed,
        Fixed::from_int(280),
        "full-HP target un-slowed by Chakram"
    );

    s.hero(ts).cast(Ab::RETURN_CHAKRAM).until_cast();
    s.wait_until(secs(1.5), "Return Chakram removes disarm", |s| {
        !s.view(ts).has_effect(Ef::CHAKRAM_DISARM)
    });

    s.hero(ts).refresh_hero(true, true);
    s.hero(ts).cast_on(Ab::CHAKRAM, foe_pos).until_cast();
    assert!(s.view(ts).has_effect(Ef::CHAKRAM_DISARM));
    s.hero(ts).reset_hero();
    s.advance(ms(100));
    assert!(!s.view(ts).has_effect(Ef::CHAKRAM_DISARM));
    assert!(!s.view(ts).has_effect(Ef::FLAMETHROWER));

    // 2. Dormant Whirling Death & Chakram debuffs during BKB activate once BKB ends!
    let (mut sb, [tsb, foeb]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SHREDDER)
                .at(HOME)
                .level(7)
                .learn(Ab::WHIRLING_DEATH, 4)
                .learn(Ab::CHAKRAM, 1),
            SeatSpec::dire(HeroId::PUDGE)
                .at(HOME + Vec2::from_ints(200, 0))
                .level(15)
                .item("item_black_king_bar"),
        ])
        .build();
    sb.hero(tsb).control(tsb, ControlKind::Disarm, secs(15.0));
    sb.hero(foeb).control(foeb, ControlKind::Disarm, secs(15.0));
    let orig_ms = sb.view(foeb).move_speed;
    let orig_str = sb.view(foeb).attributes.strength;
    sb.hero(foeb).use_item("item_black_king_bar").until_cast();
    sb.advance(secs(8.0));
    let fpos = sb.view(foeb).pos;
    sb.hero(tsb).cast(Ab::WHIRLING_DEATH).until_cast();
    sb.hero(tsb).cast_on(Ab::CHAKRAM, fpos).until_cast();
    sb.advance(ms(400));
    assert!(sb.view(foeb).has_effect(Ef::WHIRLING_DEATH_DEBUFF));
    assert_eq!(sb.view(foeb).move_speed, orig_ms);
    assert_eq!(sb.view(foeb).attributes.strength, orig_str);
    sb.hero(foeb).set_pools(50, 100);
    sb.wait_until(
        secs(1.5),
        "BKB expires and dormant Whirling Death + Chakram slow activate",
        |s| {
            !s.view(foeb).has_status(StatusFlags::DEBUFF_IMMUNE)
                && s.view(foeb).move_speed < orig_ms
                && s.view(foeb).attributes.strength < orig_str
        },
    );

    // 3. Fog privacy: Chakram TreeFelled event is delivered ONLY to team that sees the spot.
    let open = Vec2::from_ints(9000, 9000);
    let (mut sf, [tsf, foef]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(false)
        .seats([
            SeatSpec::radiant(HeroId::SHREDDER)
                .at(open)
                .level(7)
                .learn(Ab::CHAKRAM, 1),
            SeatSpec::dire(HeroId::PUDGE)
                .at(open + Vec2::from_ints(1100, 0))
                .level(10),
        ])
        .build();
    sf.start_game();
    sf.time_of_day(true);
    let tree_spot = open + Vec2::from_ints(1100, 140);
    plant_tree(&mut sf, foef, tree_spot);
    let mf = sf.checkpoint();
    sf.hero(tsf).cast_on(Ab::CHAKRAM, tree_spot).until_cast();
    sf.wait_until(secs(2.0), "Dire observes TreeFelled", |s| {
        s.events_for(foef)
            .since(mf)
            .all()
            .any(|ev| matches!(ev.kind, EventKind::TreeFelled { .. }))
    });
    assert!(
        !sf.events_for(tsf)
            .since(mf)
            .all()
            .any(|ev| matches!(ev.kind, EventKind::TreeFelled { .. })),
        "Radiant does not see TreeFelled in fog"
    );

    // 4. Ability Draft: Chakram recall replaces Chakram in its projected slot on a full 8-slot bar.
    let (mut sd, [sven, fd]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .ability_draft(vec![
            DraftedKit::from_picks(
                SlotId(0),
                [Ab::RAZE_NEAR, Ab::FLAK_CANNON, Ab::WHIRLING_DEATH],
                Ab::CHAKRAM,
            ),
            DraftedKit::from_picks(
                SlotId(1),
                [Ab::MEAT_HOOK, Ab::ROT, Ab::MEAT_SHIELD],
                Ab::DISMEMBER,
            ),
        ])
        .seats([
            SeatSpec::radiant(HeroId::SVEN)
                .at(HOME)
                .level(18)
                .learn(Ab::WHIRLING_DEATH, 4)
                .learn(Ab::CHAKRAM, 3)
                .shard()
                .scepter(),
            SeatSpec::dire(HeroId::PUDGE).at(HOME + Vec2::from_ints(200, 0)),
        ])
        .build();
    assert_eq!(
        sd.view(sven).abilities.len(),
        bota_proto::game_limits::MAX_ABILITY_SLOTS
    );
    let chakram_idx = sd
        .view(sven)
        .abilities
        .iter()
        .position(|a| a.id == Ab::CHAKRAM)
        .expect("Chakram slot");
    sd.hero(sven)
        .cast(Ab::FLAMETHROWER)
        .until_effect(sven, Ef::FLAMETHROWER);
    let aim = sd.view(fd).pos;
    sd.hero(sven).cast_on(Ab::CHAKRAM, aim).until_cast();
    assert_eq!(
        sd.view(sven).abilities[chakram_idx].id,
        Ab::RETURN_CHAKRAM,
        "Return Chakram replaces Chakram in same slot"
    );
    sd.hero(sven).cast(Ab::RETURN_CHAKRAM).until_cast();
    sd.wait_until(secs(1.5), "Chakram returns and restores slot", |s| {
        !s.view(sven).has_effect(Ef::CHAKRAM_DISARM)
            && s.view(sven).abilities[chakram_idx].id == Ab::CHAKRAM
    });
}

#[test]
fn shredder_stationary_chakram_cuts_trees_planted_inside_its_radius() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::TestServer;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [timber, axe]) = TestServer::arena_duel_at(HeroId::SHREDDER, HeroId::AXE, 1200);
    s.hero(timber)
        .level(6)
        .skills(&[(AbilityId::CHAKRAM, 1)])
        .at(ARENA_WEST)
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    s.hero(axe)
        .item("item_branches")
        .at(arena_east(450))
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    s.hero(timber)
        .cast_on(AbilityId::CHAKRAM, arena_east(300))
        .until_cast();
    s.advance(secs(1.0));
    s.hero(axe)
        .use_item_on("item_branches", arena_east(340))
        .until_cast();
    s.advance(ms(150));
    assert!(!s.view_of(timber).planted_trees.is_empty());
    s.advance(secs(1.6));
    assert!(s.view_of(timber).planted_trees.is_empty());
}

#[test]
fn timbersaw_scepter_reactive_armor_does_not_count_illusions() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::TestServer;
    use bota_testkit::east;
    use bota_testkit::secs;

    let (mut s, [timber, axe]) = TestServer::arena_duel_at(HeroId::SHREDDER, HeroId::AXE, 180);
    s.hero(timber)
        .learn(AbilityId::REACTIVE_ARMOR, 1)
        .item("item_ultimate_scepter");
    s.hero(axe).item(ItemId::MANTA).use_item(ItemId::MANTA);
    s.wait_until(secs(1.0), "2 Manta illusions", |s| {
        s.illusions_of(axe).len() >= 2
    });
    s.hero(axe).at(east(ARENA_WEST, 2000));
    s.hero(timber).cast(AbilityId::REACTIVE_ARMOR);
    s.advance(secs(2.0));
    let total: u32 = s.view(timber).barriers.iter().map(|b| b.remaining).sum();
    assert_eq!(total, 350);
}

#[test]
fn timbersaw_flamethrower_ignores_invulnerable_enemies() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_proto::StatusFlags;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [timber, axe]) = TestServer::arena_duel_at(HeroId::SHREDDER, HeroId::AXE, 180);
    s.hero(timber).item("item_aghanims_shard").face_toward(axe);
    s.hero(axe)
        .item(ItemId::CYCLONE)
        .use_item_on(ItemId::CYCLONE, axe);
    s.wait_until(secs(0.5), "Axe cycloned", |s| {
        s.view(axe).has_status(StatusFlags::INVULNERABLE)
    });
    s.hero(timber).cast(AbilityId::FLAMETHROWER);
    s.advance(secs(1.3));
    assert!(s.view(axe).has_status(StatusFlags::INVULNERABLE));
    assert!(!s.view(axe).has_effect(EffectId::FLAMETHROWER_DAMAGE));
}

/// H3-089 (M4): `shredder_reactive_armor` grants creep stacks (1), not hero stacks (4), from
/// enemy illusion attacks.
#[test]
fn shredder_reactive_armor_does_not_grant_hero_stacks_from_illusion() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::ItemId;
    use bota_proto::RulePreset;
    use bota_proto::Vec2;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    const RIVER: Vec2 = Vec2::from_ints(8700, 8800);

    let (mut s, [timber, axe]) = TestServer::arena([
        Seat::rad(HeroId::SHREDDER)
            .at(RIVER)
            .level(15)
            .max_abilities(),
        Seat::dire(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(150, 0))
            .level(15)
            .item(ItemId::MANTA),
    ])
    .preset(RulePreset::SoloMid)
    .seed(14)
    .build();

    let ills = s.spawn_manta_illusions(axe);
    // Move real Axe away so only his illusion attacks Timbersaw.
    s.hero(axe).at(RIVER + Vec2::from_ints(1200, 0)).stop();

    s.unit(ills[0]).attack(timber).until_hit_on(timber);
    let first_stacks = s
        .view(timber)
        .effect_from(Inflictor::Ability(AbilityId::REACTIVE_ARMOR))
        .and_then(|e| e.stacks)
        .expect("precondition: illusion attack must trigger Reactive Armor");
    assert_eq!(
        first_stacks, 1,
        "Dota 7.42a: Enemy illusion attack must grant 1 creep stack of Reactive Armor, not 4 hero stacks (got {first_stacks})"
    );
}
