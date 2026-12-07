//! Protocol-only causal E2E tests for Viper (`npc_dota_hero_viper`).
//!
//! Note: `viper_state_contributes_to_world_hash` stays `KEPT_INTERNAL` in `bota_server`.

use bota_core::{Talent, exact_attack_speed};
use bota_proto::{
    AbilityId, ControlKind, EffectId, Fixed, HeroId, ItemId, RejectReason, StatusFlags, Team,
    UnitKind, Vec2,
};
use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, assert_fixed_near, secs};

#[test]
fn poison_attack_autocast_stacking_dot_slow_mr_and_shard_building_targeting() {
    let (mut s, [v, foe]) = TestServer::builder()
        .arena_defaults()
        .immortal_heroes(true)
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::VIPER)
                .at(ARENA_WEST)
                .level(15)
                .learn(AbilityId::POISON_ATTACK, 4),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(400, 0)),
        ])
        .build();
    s.disarm_all(&[foe], secs(120.0));
    let base_mr = s.view(foe).magic_resist;
    let base_armor = s.view(foe).armor;

    // Toggle autocast on Poison Attack and land attacks.
    s.hero(v).toggle_auto(AbilityId::POISON_ATTACK);
    assert!(s.view(v).ability(AbilityId::POISON_ATTACK).on);

    let mana0 = s.view(v).mana;
    s.hero(v).attack(foe);
    s.advance(secs(2.0));
    assert!(s.view(v).mana < mana0, "autocast Poison Attack spends mana");
    let stacks = s
        .view(foe)
        .effect_stacks(EffectId::VIPER_POISON_ATTACK_SLOW)
        .expect("Poison Attack stacks applied");
    assert!((1..=6).contains(&stacks), "max_stacks 6 without Shard");
    let expected_ms = Fixed::from_int(280)
        .mul_ratio(100 - 12 * (stacks as i32), 100)
        .max(Fixed::from_int(100));
    assert_fixed_near(
        s.view(foe).move_speed,
        expected_ms,
        bota_proto::Fixed { raw: 4 },
        "Poison Attack slow on Pudge",
    );
    assert!(s.view(foe).magic_resist < base_mr);

    // Grant Shard + L15 +15% talent -> stacks up to 8 with -1 armor/stack.
    s.hero(v)
        .shard()
        .talent(Talent::PoisonAttackPct)
        .refresh_hero(false, true);
    s.wait_until(secs(10.0), "8 Poison Attack stacks with Shard", |srv| {
        srv.view(foe)
            .effect_stacks(EffectId::VIPER_POISON_ATTACK_SLOW)
            == Some(8)
    });
    assert_eq!(
        s.view(foe).armor,
        base_armor - Fixed::from_int(8),
        "Shard shreds -1 armor per stack"
    );
    s.hero(v).stop();

    // Building targeting: without Shard manual cast on enemy tower fails (WrongTargetKind);
    // with Shard both autocast and manual cast affect enemy towers, while allied tower stays rejected.
    let (mut sb, [vb, _foeb]) = TestServer::arena_duel_facing(HeroId::VIPER, HeroId::PUDGE, 1500);
    sb.hero(vb).level(15).learn(AbilityId::POISON_ATTACK, 4);
    let (enemy_tower_id, enemy_tower_pos) = sb
        .view_of(vb)
        .units
        .iter()
        .find(|u| {
            u.team == Team::Dire
                && u.kind == UnitKind::Tower
                && (u.statuses.bits & StatusFlags::INVULNERABLE) == 0
        })
        .map(|u| (u.id, u.pos))
        .expect("vulnerable Dire tower");
    let (allied_tower_id, _) = sb
        .view_of(vb)
        .units
        .iter()
        .find(|u| u.team == Team::Radiant && u.kind == UnitKind::Tower)
        .map(|u| (u.id, u.pos))
        .expect("Radiant tower");
    let enemy_tower = sb.unit_handle(vb, enemy_tower_id);
    let allied_tower = sb.unit_handle(vb, allied_tower_id);
    sb.hero(vb).at(enemy_tower_pos + Vec2::from_ints(-400, 0));

    sb.hero(vb)
        .try_cast_on(AbilityId::POISON_ATTACK, enemy_tower)
        .expect_rejected(RejectReason::WrongTargetKind);

    sb.hero(vb).shard();
    sb.hero(vb)
        .try_cast_on(AbilityId::POISON_ATTACK, allied_tower)
        .expect_rejected(RejectReason::WrongTargetKind);
    sb.hero(vb)
        .cast_on(AbilityId::POISON_ATTACK, enemy_tower)
        .until_hit_within(secs(2.0));
    assert!(
        sb.unit_view(enemy_tower)
            .has_effect(EffectId::VIPER_POISON_ATTACK_SLOW),
        "manual Shard Poison Attack applies debuff to enemy tower"
    );
}

#[test]
fn nethertoxin_ramping_dot_attack_slow_and_l25_expanding_radius() {
    let (mut s, [v, foe]) = TestServer::builder()
        .arena_defaults()
        .immortal_heroes(true)
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::VIPER)
                .at(ARENA_WEST)
                .level(25)
                .learn(AbilityId::NETHERTOXIN, 4)
                .talent(Talent::NethertoxinDps)
                .talent(Talent::NethertoxinRadius),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(480, 0)),
        ])
        .build();
    s.disarm_all(&[v, foe], secs(30.0));
    s.hero(v).control(foe, ControlKind::Root, secs(10.0));
    let base_as = exact_attack_speed(s.view(foe).as_view());

    s.hero(v)
        .cast_on(AbilityId::NETHERTOXIN, ARENA_WEST)
        .until_cast_within(secs(1.0));
    s.wait_for_no_projectiles(v, secs(1.0));
    assert!(
        !s.view(foe).has_effect(EffectId::VIPER_NETHERTOXIN),
        "foe at 480u is outside initial 400 radius"
    );

    // L25 talent expands radius (+25 every 0.5s) past 480u within ~2.5s.
    let mark = s.checkpoint();
    s.wait_for_effect(foe, EffectId::VIPER_NETHERTOXIN, secs(3.5));
    assert_eq!(
        exact_attack_speed(s.view(foe).as_view()),
        base_as - Fixed::from_int(60),
        "L4 Nethertoxin slows attack speed by 60"
    );
    s.advance(secs(2.0));
    assert!(
        s.events_for(v)
            .since(mark)
            .damaged(foe)
            .by_ability(AbilityId::NETHERTOXIN)
            .total()
            > 0,
        "Nethertoxin deals ramping DoT"
    );
}

#[test]
fn corrosive_skin_passive_mr_retaliation_break_and_scepter() {
    let (mut s, [v, foe]) = TestServer::arena_duel_facing(HeroId::VIPER, HeroId::PUDGE, 300);
    s.hero(v)
        .level(10)
        .learn(AbilityId::NETHERTOXIN, 4)
        .learn(AbilityId::CORROSIVE_SKIN, 4)
        .talent(Talent::CorrosiveSkinDps);
    s.hero(foe).item("item_moon_shard");
    s.disarm_all(&[v, foe], secs(60.0));

    // Passive +25% multiplicative MR at L4 (total ~47.03%).
    let mr_with_cs = (s.view(v).magic_resist * Fixed::from_int(10_000)).to_int();
    assert!(
        (mr_with_cs - 4703).abs() <= 1,
        "Corrosive Skin L4 MR ~4703bp, got {mr_with_cs}"
    );

    // Break disables passive MR (drops to intelligence MR ~2937bp).
    s.hero(foe).clear_modifiers(foe);
    s.apply_silver_edge_break(v);
    let mr_broken = (s.view(v).magic_resist * Fixed::from_int(10_000)).to_int();
    assert!(
        (mr_broken - 2937).abs() <= 1,
        "Break leaves intelligence MR ~2937bp, got {mr_broken}"
    );
    s.wait_for_status_end(v, StatusFlags::BROKEN, secs(6.0));
    s.disarm_all(&[v, foe], secs(60.0));

    // Enemy damaging Viper within 1200 receives Corrosive Skin (-36 AS + Magical DoT).
    let foe_as0 = exact_attack_speed(s.view(foe).as_view());
    let mark = s.checkpoint();
    s.hit_with_dagon(foe, v);
    assert!(s.view(foe).has_effect(EffectId::VIPER_CORROSIVE_SKIN_SLOW));
    assert_eq!(
        exact_attack_speed(s.view(foe).as_view()),
        foe_as0 - Fixed::from_int(36)
    );
    s.advance(secs(1.2));
    assert!(
        s.events_for(v)
            .since(mark)
            .damaged(foe)
            .by_ability(AbilityId::CORROSIVE_SKIN)
            .total()
            > 0
    );

    // Scepter: 4x AS slow (-144) within 500 radius, and standing in Nethertoxin boosts MR.
    s.hero(v).scepter().refresh_hero(false, true);
    s.hit_with_dagon(foe, v);
    assert_eq!(
        exact_attack_speed(s.view(foe).as_view()),
        foe_as0 - Fixed::from_int(36 * 4),
        "Scepter applies 4x Corrosive Skin AS slow within 500 radius"
    );

    let v_pos = s.view(v).pos;
    s.hero(v)
        .cast_on(AbilityId::NETHERTOXIN, v_pos)
        .until_cast_within(secs(1.0));
    s.advance(secs(4.2));
    assert!(
        (s.view(v).magic_resist * Fixed::from_int(10_000)).to_int() > mr_with_cs,
        "Scepter standing in Nethertoxin boosts Corrosive Skin MR"
    );
}

#[test]
fn viper_strike_pierces_bkb_breaks_decays_slow_talents_ticks_and_linkens() {
    // 1. BKB pierce, Break, undispellable, L25 half cost/CD, slow decay, DoT.
    let (mut s, [v, foe]) = TestServer::builder()
        .arena_defaults()
        .immortal_heroes(true)
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::VIPER)
                .at(ARENA_WEST)
                .level(25)
                .learn(AbilityId::VIPER_STRIKE, 3)
                .talent(Talent::ViperStrikeDuration)
                .talent(Talent::ViperStrikeDps)
                .talent(Talent::ViperStrikeCost),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(400, 0)),
        ])
        .build();
    s.disarm_all(&[v, foe], secs(30.0));
    assert_eq!(
        s.view(v).ability(AbilityId::VIPER_STRIKE).mana_cost,
        Some(100)
    );

    s.activate_bkb(foe);
    let ms0 = s.view(foe).move_speed;
    let mark = s.checkpoint();
    s.hero(v)
        .cast_on(AbilityId::VIPER_STRIKE, foe)
        .until_cast_within(secs(1.0));
    let cd = s
        .view(v)
        .ability_cooldown_remaining(AbilityId::VIPER_STRIKE);
    assert!(
        cd >= secs(14.5) && cd <= secs(15.1),
        "L25 talent halves L3 Viper Strike CD to 15s, got {cd:?}"
    );
    s.wait_for_effect(foe, EffectId::VIPER_STRIKE_SLOW, secs(1.5));
    assert!(
        s.view(foe).is_broken(),
        "Viper Strike applies Break through BKB"
    );
    let ms_early = s.view(foe).move_speed;
    assert!(ms_early < ms0);

    // Undispellable.
    s.basic_dispel_debuffs(foe);
    assert!(s.view(foe).has_effect(EffectId::VIPER_STRIKE_SLOW));

    s.advance(secs(4.0));
    assert!(
        s.view(foe).move_speed > ms_early,
        "Viper Strike slow decays"
    );
    assert!(
        s.events_for(v)
            .since(mark)
            .damaged(foe)
            .by_ability(AbilityId::VIPER_STRIKE)
            .total()
            > 0
    );

    // 2. Linken's Sphere blocks Viper Strike on impact.
    let (mut sl, [vl, foel]) = TestServer::arena_duel_facing(HeroId::VIPER, HeroId::PUDGE, 400);
    sl.hero(vl).level(6).learn(AbilityId::VIPER_STRIKE, 1);
    sl.hero(foel).item(ItemId::LINKENS_SPHERE);
    sl.disarm_all(&[vl, foel], secs(15.0));
    sl.hero(vl)
        .cast_on(AbilityId::VIPER_STRIKE, foel)
        .until_cast_within(secs(1.0));
    sl.wait_for_no_projectiles(vl, secs(1.5));
    assert!(!sl.view(foel).has_effect(EffectId::VIPER_STRIKE_SLOW));

    // 3. Exact DoT tick counts: 6 ticks in 6s base, 7 ticks in 7s with L10 +1s talent.
    for (with_talent, expected) in [(false, 6usize), (true, 7usize)] {
        let (mut st, [vt, foet]) = TestServer::builder()
            .arena_defaults()
            .immortal_heroes(true)
            .facing_each_other()
            .seats([
                SeatSpec::radiant(HeroId::VIPER)
                    .at(ARENA_WEST)
                    .level(10)
                    .learn(AbilityId::VIPER_STRIKE, 1),
                SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(400, 0)),
            ])
            .build();
        if with_talent {
            st.hero(vt).talent(Talent::ViperStrikeDuration);
        }
        st.disarm_all(&[vt, foet], secs(15.0));
        let m = st.checkpoint();
        st.hero(vt)
            .cast_on(AbilityId::VIPER_STRIKE, foet)
            .until_cast_within(secs(1.0));
        st.wait_for_effect(foet, EffectId::VIPER_STRIKE_SLOW, secs(1.5));
        st.wait_for_effect_end(foet, EffectId::VIPER_STRIKE_SLOW, secs(9.0));
        let ticks = st
            .events_for(vt)
            .since(m)
            .damaged(foet)
            .by_ability(AbilityId::VIPER_STRIKE)
            .amounts()
            .len();
        assert_eq!(ticks, expected, "with_talent={with_talent}");
    }
}

#[test]
fn nose_dive_scepter_dive_spawns_nethertoxin_and_corrosive_skin_through_break() {
    let (mut s, [v, foe]) = TestServer::arena_duel_facing(HeroId::VIPER, HeroId::PUDGE, 500);
    s.hero(v)
        .level(12)
        .learn(AbilityId::NETHERTOXIN, 3)
        .learn(AbilityId::CORROSIVE_SKIN, 4);
    assert!(
        s.view(v).ability_level(AbilityId::NOSE_DIVE).unwrap_or(0) == 0,
        "Nose Dive locked without Scepter"
    );

    s.hero(v).scepter();
    assert_eq!(s.view(v).ability_level(AbilityId::NOSE_DIVE), Some(1));

    // Break Viper: Nose Dive still splashes Corrosive Skin on landing.
    s.apply_silver_edge_break(v);
    s.disarm_all(&[v, foe], secs(15.0));

    let dest = ARENA_WEST + Vec2::from_ints(450, 0);
    s.hero(v)
        .cast_on(AbilityId::NOSE_DIVE, dest)
        .until_cast_within(secs(1.0));
    assert!(s.view(v).has_effect(EffectId::VIPER_NOSE_DIVE));
    s.wait_for_effect_end(v, EffectId::VIPER_NOSE_DIVE, secs(2.0));
    assert!(s.view(v).pos.within(dest, Fixed::from_int(48)));
    assert!(
        s.ground_zone_count(v, AbilityId::NETHERTOXIN) >= 1,
        "Nose Dive releases a Nethertoxin pool on landing"
    );
    assert!(
        s.view(foe).has_effect(EffectId::VIPER_CORROSIVE_SKIN_SLOW),
        "Nose Dive splashes Corrosive Skin even while Viper is Broken"
    );
}

#[test]
fn predator_innate_scales_with_missing_hp_bkb_pierce_and_respects_break() {
    let (mut s, [v, foe]) = TestServer::builder()
        .arena_defaults()
        .immortal_heroes(true)
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::VIPER)
                .at(ARENA_WEST)
                .level(20)
                .talent(Talent::PredatorDamage),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(400, 0)),
        ])
        .build();
    s.disarm_all(&[foe], secs(60.0));
    s.hero(foe).set_pools(50, 100);

    let m1 = s.checkpoint();
    s.hero(v).attack(foe).until_hit_within(secs(2.0));
    s.hero(v).stop();
    assert!(
        s.events_for(v)
            .since(m1)
            .damaged(foe)
            .by_ability(AbilityId::PREDATOR)
            .total()
            > 0,
        "Predator deals separate Physical instance on missing HP"
    );

    // Pierces BKB.
    s.activate_bkb(foe);
    let m2 = s.checkpoint();
    s.hero(v).attack(foe).until_hit_within(secs(2.0));
    s.hero(v).stop();
    assert!(
        s.events_for(v)
            .since(m2)
            .damaged(foe)
            .by_ability(AbilityId::PREDATOR)
            .total()
            > 0,
        "Predator Physical damage pierces BKB"
    );

    // Disabled by Break.
    s.hero(foe).clear_modifiers(foe);
    s.apply_silver_edge_break(v);
    s.disarm_all(&[foe], secs(60.0));
    let m3 = s.checkpoint();
    s.hero(v).attack(foe).until_hit_within(secs(2.0));
    s.hero(v).stop();
    assert_eq!(
        s.events_for(v)
            .since(m3)
            .damaged(foe)
            .by_ability(AbilityId::PREDATOR)
            .total(),
        0,
        "Break disables Predator innate damage"
    );
}

#[test]
fn manual_poison_attack_matches_attack_windup_and_cadence() {
    let measure = |manual_orb: bool| {
        let (mut s, [v, foe]) = TestServer::builder()
            .arena_defaults()
            .facing_each_other()
            .seats([
                SeatSpec::radiant(HeroId::VIPER)
                    .at(ARENA_WEST)
                    .level(10)
                    .learn(AbilityId::POISON_ATTACK, 4),
                SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(400, 0)),
            ])
            .build();
        let t0 = s.game_time();
        if manual_orb {
            s.hero(v)
                .cast_on(AbilityId::POISON_ATTACK, foe)
                .until_damage_on(foe);
        } else {
            s.hero(v).attack(foe).until_damage_on(foe);
        }
        s.game_time() - t0
    };
    let attack_dt = measure(false);
    let orb_dt = measure(true);
    let diff = attack_dt.abs_diff(orb_dt);
    assert!(
        diff <= secs(0.05),
        "manual Poison Attack windup must match normal attack ({orb_dt:?} vs {attack_dt:?})"
    );
}

#[test]
fn viper_corrosive_skin_does_not_reflect_back_into_blade_mail() {
    use bota_proto::{AbilityId, EffectId, HeroId, ItemId};
    use bota_testkit::{ARENA_EAST, ARENA_WEST, SeatSpec, TestServer, item, ms, secs};
    // COMB-12: Viper Corrosive Skin (reflected=true) does NOT reflect back into Sven's Blade Mail.
    let (mut srv12, [viper12, sven12]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::VIPER)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::CORROSIVE_SKIN, 4)
                .item(ItemId::HEART),
            SeatSpec::dire(HeroId::SVEN)
                .at(ARENA_EAST)
                .level(7)
                .learn(AbilityId::STORM_BOLT, 1)
                .item(item("item_blade_mail")),
        ])
        .build();
    srv12.hero(sven12).refresh();
    srv12.hero(sven12).use_item(item("item_blade_mail"));
    srv12.advance(ms(67));
    srv12.hero(sven12).cast_on(AbilityId::STORM_BOLT, viper12);
    srv12.wait_until(secs(1.5), "Corrosive Skin procs on Sven", |s| {
        s.view(sven12)
            .has_effect(EffectId::VIPER_CORROSIVE_SKIN_SLOW)
    });
    srv12.hero(sven12).stop();
    srv12.hero(viper12).stop();
    let v_hp0 = srv12.view(viper12).hp;
    let s_hp0 = srv12.view(sven12).hp;
    srv12.advance(secs(2.0));
    assert!(
        s_hp0 - srv12.view(sven12).hp > 10,
        "COMB-12 precondition: Corrosive Skin damaged Sven"
    );
    assert!(
        srv12.view(viper12).hp >= v_hp0,
        "COMB-12: reflected Corrosive Skin must not bounce back via Blade Mail"
    );
}

#[test]
fn predator_does_not_add_damage_against_a_wounded_neutral_creep() {
    use bota_core::NeutralKind;
    use bota_proto::AbilityId;
    use bota_proto::DamageKind;
    use bota_proto::EntityId;
    use bota_proto::EventKind;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::Order;
    use bota_proto::Target;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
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

    let (mut s, [viper, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::VIPER).at(ARENA_WEST),
            SeatSpec::dire(HeroId::AXE).at(arena_east(1500)),
        ])
        .build();
    let _ = axe;
    s.hero(viper).level(18).max_abilities();
    let (_cent_h, cent_pos) = s.spawn_camp_neutral(viper, NeutralKind::CentaurKhan);
    s.hero(viper).at(cent_pos + Vec2::from_ints(-120, 0)).stop();
    let cid = camp_neutral_id(&s, viper, NeutralKind::CentaurKhan, cent_pos);
    s.hero(viper).damage_on(cid, 500, DamageKind::Pure);
    let mark = s.checkpoint();
    s.hero(viper).order(Order::Attack {
        target: Target::Unit(cid),
    });
    s.wait_until(secs(1.5), "Viper hits Centaur", |s| {
        s.events_for(viper)
            .since(mark)
            .damaged_unit(cid)
            .by_attack()
            .count()
            >= 1
    });
    assert!(!has_ability_damage(
        &s,
        viper,
        mark,
        AbilityId::PREDATOR,
        cid
    ));
}

#[test]
fn cyclone_interrupts_viper_nose_dive_and_mirana_leap() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_proto::StatusFlags;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::TestServer;
    use bota_testkit::east;
    use bota_testkit::secs;

    let check_viper = || {
        let (mut s, [viper, axe]) = TestServer::arena_duel_at(HeroId::VIPER, HeroId::AXE, 350);
        s.hero(viper).level(7).scepter();
        s.hero(axe).item(ItemId::CYCLONE);
        s.hero(viper)
            .cast_on(AbilityId::NOSE_DIVE, east(ARENA_WEST, 450))
            .until_effect(viper, EffectId::VIPER_NOSE_DIVE);
        s.hero(axe).use_item_on(ItemId::CYCLONE, viper);
        s.wait_until(secs(0.5), "Viper cycloned", |s| {
            s.view(viper).has_status(StatusFlags::INVULNERABLE)
        });
        let at_cyc = s.view(viper).pos;
        s.advance(secs(0.5));
        (at_cyc, s.view(viper).pos)
    };
    let check_mirana = || {
        let (mut s, [mirana, axe]) = TestServer::arena_duel_at(HeroId::MIRANA, HeroId::AXE, 300);
        s.hero(mirana).learn(AbilityId::LEAP, 4);
        s.hero(axe).item(ItemId::CYCLONE);
        s.hero(mirana)
            .cast(AbilityId::LEAP)
            .until_effect(mirana, EffectId::MIRANA_LEAP);
        s.hero(axe).use_item_on(ItemId::CYCLONE, mirana);
        s.wait_until(secs(0.5), "Mirana cycloned", |s| {
            s.view(mirana).has_status(StatusFlags::INVULNERABLE)
        });
        let at_cyc = s.view(mirana).pos;
        s.advance(secs(0.5));
        (at_cyc, s.view(mirana).pos)
    };
    let (v0, v1) = check_viper();
    let (m0, m1) = check_mirana();
    assert_eq!(v0, v1);
    assert_eq!(m0, m1);
}

#[test]
fn viper_illusion_deals_scaled_predator_damage() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::ItemId;
    use bota_testkit::TestServer;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [viper, axe]) = TestServer::arena_duel_at(HeroId::VIPER, HeroId::AXE, 350);
    s.hero(viper)
        .level(10)
        .item(ItemId::MANTA)
        .use_item(ItemId::MANTA);
    s.hero(axe).set_pools(40, 100);
    s.wait_until(secs(0.5), "Viper illusion spawns", |s| {
        !s.illusions_of(viper).is_empty()
    });
    let ill = s.illusions_of(viper)[0];
    s.hero(viper).stop();
    let mark = s.checkpoint();
    s.unit(ill).attack(axe).until_hit();
    s.advance(ms(70));
    let dmgs = s
        .events_for(viper)
        .since(mark)
        .damaged(axe)
        .by_source(ill.id())
        .by(Inflictor::Ability(AbilityId::PREDATOR))
        .amounts();
    assert!(
        !dmgs.is_empty() && (1..=6).contains(&dmgs[0]),
        "dmgs={dmgs:?}"
    );
}

/// H3-252 (M5): `viper_viper_strike` must be reflected by Lotus Orb (`Echo Shell`).
/// Live Dota 7.42a Run 1: `viper_reflected_by_lotus = true`.
#[test]
fn viper_strike_is_reflected_by_lotus_orb() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_proto::RulePreset;
    use bota_proto::Vec2;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    const RIVER: Vec2 = Vec2::from_ints(8700, 8800);

    let (mut s, [viper, axe]) = TestServer::arena([
        Seat::rad(HeroId::VIPER).at(RIVER).level(15).max_abilities(),
        Seat::dire(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(300, 0))
            .level(15)
            .item(ItemId::LOTUS_ORB),
    ])
    .preset(RulePreset::SoloMid)
    .seed(15)
    .build();

    s.hero(axe).use_item_on(ItemId::LOTUS_ORB, axe).until_cast();
    s.hero(viper)
        .cast_on(AbilityId::VIPER_STRIKE, axe)
        .until_effect(viper, EffectId::VIPER_STRIKE_SLOW);
}

/// H3-253 (M9): `viper_viper_strike` (lvl 1: 70 dps over 6s) must deal all 6 damage ticks, not 5.
#[test]
fn viper_strike_deals_all_six_damage_ticks_over_six_seconds() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::RulePreset;
    use bota_proto::Vec2;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    const RIVER: Vec2 = Vec2::from_ints(8700, 8800);

    let (mut s, [viper, axe]) = TestServer::arena([
        Seat::rad(HeroId::VIPER)
            .at(RIVER)
            .level(7)
            .learn(AbilityId::VIPER_STRIKE, 1),
        Seat::dire(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(250, 0))
            .level(21),
    ])
    .preset(RulePreset::SoloMid)
    .seed(34)
    .passive()
    .build();

    let ticks = s
        .measure(viper, |s| {
            s.hero(viper)
                .cast_on(AbilityId::VIPER_STRIKE, axe)
                .until_effect(axe, EffectId::VIPER_STRIKE_SLOW);
            s.wait_effect_end(axe, EffectId::VIPER_STRIKE_SLOW);
        })
        .damaged(axe)
        .by_ability(AbilityId::VIPER_STRIKE)
        .positive()
        .count();
    assert_eq!(
        ticks, 6,
        "Dota 7.42a: Viper Strike (6s duration, 1s interval) must emit 6 damage ticks, not 5 (got {ticks})"
    );
}
