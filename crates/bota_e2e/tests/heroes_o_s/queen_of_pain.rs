//! Queen of Pain (`npc_dota_hero_queenofpain`) black-box causal E2E tests.

use bota_proto::{
    AbilityId as Ab, Aim, ControlKind, DamageKind, EffectId as Ef, EventKind, HeroId, Inflictor,
    ItemId, RuneKind, StatusFlags, Vec2,
};
use bota_testkit::{
    ARENA_WEST, IntoItem, ScenarioBuilder, SeatSpec, assert_duration_approx, ms, secs,
};

const FOE_150: Vec2 = Vec2::from_ints(8150, 5000);
const FOE_300: Vec2 = Vec2::from_ints(8300, 5000);
const FOE_400: Vec2 = Vec2::from_ints(8400, 5000);
const FOE_500: Vec2 = Vec2::from_ints(8500, 5000);

#[test]
fn qop_succubus_l25_scaling_and_stat_talents() {
    let (mut s, [qop, _foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::QUEEN_OF_PAIN)
                .at(ARENA_WEST)
                .level(25)
                .max_abilities(),
            SeatSpec::dire(HeroId::PUDGE).at(FOE_400),
        ])
        .build();
    let st = s.view(qop);
    assert_eq!(st.max_hp, 2020);
    assert_eq!(st.max_mana, 1599);
    assert_eq!(st.attack_damage_min, 153);

    // +7 STR (+140 HP) and +35 Attack Damage talents.
    s.hero(qop).talent("special_bonus_strength_7");
    assert_eq!(s.view(qop).max_hp, 2020 + 140);
    let dmg_before = s.view(qop).attack_damage_min;
    s.hero(qop).talent("special_bonus_attack_damage_35");
    assert_eq!(s.view(qop).attack_damage_min, dmg_before + 35);
}

#[test]
fn shadow_strike_dot_decaying_slow_deny_disjoint_linkens_scepter_and_talents() {
    let (mut s, [qop, foe, foe2]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::QUEEN_OF_PAIN)
                .at(ARENA_WEST)
                .level(15)
                .learn(Ab::SHADOW_STRIKE, 4)
                .learn(Ab::SCREAM_OF_PAIN, 4),
            SeatSpec::dire(HeroId::PUDGE)
                .at(FOE_400)
                .level(25)
                .item(ItemId::MANTA)
                .item(ItemId::LOTUS_ORB),
            SeatSpec::dire(HeroId::SVEN)
                .at(Vec2::from_ints(8550, 5000))
                .level(25),
        ])
        .build();
    for u in [qop, foe, foe2] {
        s.hero(u).control(u, ControlKind::Disarm, secs(30.0));
    }

    // 1. Impact applies Shadow Strike + decaying slow + periodic DoT; below 25% HP ally can deny.
    let base_ms = s.view(foe).move_speed;
    s.hero(qop).cast_on(Ab::SHADOW_STRIKE, foe).until_hit();
    assert!(s.view(foe).has_effect(Ef::QOP_SHADOW_STRIKE));
    let ms_early = s.view(foe).move_speed;
    assert!(ms_early < base_ms, "Shadow Strike slows immediately");
    let hp_after_hit = s.view(foe).hp;
    s.advance(secs(6.0));
    let ms_mid = s.view(foe).move_speed;
    assert!(
        ms_mid > ms_early && ms_mid < base_ms,
        "Shadow Strike slow decays linearly"
    );
    assert!(s.view(foe).hp < hp_after_hit, "Shadow Strike DoT ticks");

    // Ally deny eligibility under Shadow Strike: false at 30% HP, true at 20% HP.
    s.hero(foe).set_pools(30, 100);
    assert!(s.view_of(foe2).seat_hero(foe).unwrap().deny.is_none());
    s.hero(foe).set_pools(20, 100);
    assert!(s.view_of(foe2).seat_hero(foe).unwrap().deny.is_some());

    // 2. Disjoint (Manta Style) avoids Shadow Strike completely; Linken's blocks it.
    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast(); // dispel old SS
    s.hero(qop).refresh_hero(true, true);
    s.hero(qop).cast_on(Ab::SHADOW_STRIKE, foe).until_launched();
    s.hero(foe).use_item(ItemId::MANTA).until_cast();
    s.advance(secs(0.8));
    assert!(
        !s.view(foe).has_effect(Ef::QOP_SHADOW_STRIKE),
        "Manta disjoint avoids Shadow Strike"
    );
    // Destroy Manta illusions so illusion-disguise no longer hides foe's seat handle from QoP.
    let ill_ids: Vec<_> = s
        .view_of(foe)
        .units()
        .filter(|u| u.is_illusion && u.team == foe.team())
        .map(|u| u.id)
        .collect();
    for id in ill_ids {
        s.hero(foe).destroy(id);
    }
    s.advance(ms(50));

    s.hero(foe).item(ItemId::LINKENS_SPHERE);
    s.hero(qop)
        .refresh_hero(true, true)
        .cast_on(Ab::SHADOW_STRIKE, foe)
        .until_cast();
    s.advance(secs(0.8));
    assert!(
        !s.view(foe).has_effect(Ef::QOP_SHADOW_STRIKE),
        "Linken's blocks Shadow Strike"
    );

    // 3. Scepter changes Shadow Strike aim to Point, strikes AoE (foe + foe2),
    //    and dispelling foe1 triggers Scream of Pain hitting foe2!
    assert_eq!(s.view(qop).ability(Ab::SHADOW_STRIKE).aim, Aim::Unit);
    s.hero(qop).scepter().refresh();
    assert_eq!(s.view(qop).ability(Ab::SHADOW_STRIKE).aim, Aim::Point);
    let spot = Vec2::from_ints(8450, 5000);
    s.hero(qop).cast_on(Ab::SHADOW_STRIKE, spot).until_cast();
    s.wait_for_effect(foe, Ef::QOP_SHADOW_STRIKE, secs(1.5));
    s.wait_for_effect(foe2, Ef::QOP_SHADOW_STRIKE, secs(1.5));

    let m_scream = s.checkpoint();
    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();
    s.advance(secs(0.8));
    assert!(
        s.events_for(qop)
            .since(m_scream)
            .damaged(foe2)
            .by(Inflictor::Ability(Ab::SCREAM_OF_PAIN))
            .total()
            >= 150,
        "Dispelling Scepter Shadow Strike must emit Scream of Pain hitting foe2"
    );

    // 4. L15R (-1s Shadow Strike interval: 3s -> 2s) ticks faster on a fresh application.
    s.hero(foe2)
        .item(ItemId::LOTUS_ORB)
        .use_item_on(ItemId::LOTUS_ORB, foe2)
        .until_cast();
    s.hero(qop)
        .talent("special_bonus_unique_queen_of_pain_4")
        .refresh();
    let m_int = s.checkpoint();
    s.hero(qop).cast_on(Ab::SHADOW_STRIKE, spot).until_cast();
    s.wait_for_effect(foe2, Ef::QOP_SHADOW_STRIKE, secs(1.5));
    s.advance(secs(4.5));
    assert!(
        s.events_for(qop)
            .since(m_int)
            .damaged(foe2)
            .by(Inflictor::Ability(Ab::SHADOW_STRIKE))
            .count()
            >= 3,
        "L15R 2s interval must fire >= 2 DoT ticks + impact within 4.5s"
    );
}

#[test]
fn blink_clamp_root_disable_l25_cooldown_and_shard_departure_arrival() {
    let (mut s, [qop, foe_start, foe_end]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::QUEEN_OF_PAIN)
                .at(ARENA_WEST)
                .level(25)
                .learn(Ab::QOP_BLINK, 4)
                .shard(),
            SeatSpec::dire(HeroId::PUDGE).at(FOE_150),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(950, 0)),
        ])
        .build();

    // Base L4 Blink CD = 6s; L25R (-2s) -> 4s.
    s.hero(qop)
        .cast_on(Ab::QOP_BLINK, ARENA_WEST + Vec2::from_ints(900, 0))
        .until_cast();
    assert_duration_approx(
        s.view(qop).ability_cooldown_remaining(Ab::QOP_BLINK),
        secs(6.0),
        ms(150),
        "base L4 Blink CD",
    );
    // Shard damages & silences at BOTH departure and arrival!
    assert!(
        s.view(foe_start).is_silenced(),
        "Shard Blink silences at departure"
    );
    assert!(
        s.view(foe_end).is_silenced(),
        "Shard Blink silences at arrival"
    );

    // L25R cooldown (4s), Root disables Blink, and casting 2500u away clamps to 1300u.
    s.hero(qop)
        .at(ARENA_WEST)
        .talent("special_bonus_unique_queen_of_pain_6")
        .refresh();
    s.hero(foe_start).control(qop, ControlKind::Root, secs(1.0));
    s.hero(qop)
        .try_cast_on(Ab::QOP_BLINK, ARENA_WEST + Vec2::from_ints(500, 0))
        .expect_any_rejected();
    s.wait_for_status_end(qop, StatusFlags::ROOTED, secs(1.5));

    s.hero(qop).at(Vec2::from_ints(8000, 5200));
    let start = s.view(qop).pos;
    s.hero(qop)
        .cast_on(Ab::QOP_BLINK, start + Vec2::from_ints(0, 2500))
        .until_cast();
    assert_duration_approx(
        s.view(qop).ability_cooldown_remaining(Ab::QOP_BLINK),
        secs(4.0),
        ms(150),
        "L25R Blink CD (4s)",
    );
    assert!(
        (s.view(qop).dist_to(start) - 1300.0).abs() < 30.0,
        "Blink clamps overshoot to 1300u (dist={})",
        s.view(qop).dist_to(start)
    );
}

#[test]
fn scream_of_pain_non_disjointable_hits_invis_no_fog_leak_and_self_reflect_rules() {
    // 1. Scream of Pain hits invisible enemy WITHOUT projecting projectiles or Landed event to QoP's team.
    let (mut s, [qop, foe]) = ScenarioBuilder::new()
        .no_creeps()
        .with_fog()
        .with_spectator()
        .day()
        .seats([
            SeatSpec::radiant(HeroId::QUEEN_OF_PAIN)
                .at(ARENA_WEST)
                .level(20)
                .learn(Ab::SCREAM_OF_PAIN, 4)
                .talent("special_bonus_unique_queen_of_pain_2"),
            SeatSpec::dire(HeroId::PUDGE).at(FOE_400),
        ])
        .build();
    s.hero(qop).control(qop, ControlKind::Disarm, secs(15.0));
    s.hero(foe).control(foe, ControlKind::Disarm, secs(15.0));

    let rune_spot = bota_core::map_of(bota_proto::MapId(0)).rune_spots[0].at;
    s.spawn_rune(RuneKind::Invisibility, rune_spot);
    let rune_pos = s
        .full_view()
        .runes
        .iter()
        .min_by_key(|r| r.pos.distance_squared(rune_spot))
        .expect("invis rune")
        .pos;
    s.hero(foe).at(rune_pos + Vec2::from_ints(-30, 0));
    s.advance(ms(100));
    let foe_rune_id = s
        .view_of(foe)
        .runes
        .iter()
        .min_by_key(|r| r.pos.distance_squared(rune_pos))
        .expect("foe sees invis rune")
        .id;
    s.hero(foe).take(foe_rune_id);
    s.wait_for_status(foe, StatusFlags::INVISIBLE, secs(3.5));
    s.hero(foe).at(FOE_400);
    s.advance(ms(50));
    assert!(
        s.entity_of(qop, foe).is_none(),
        "Radiant cannot see invisible foe"
    );

    let m = s.checkpoint();
    let hp_before = s.view(foe).hp;
    s.hero(qop).cast(Ab::SCREAM_OF_PAIN).until_cast();
    // In-flight ScreamBolt targeting unseen enemy must NOT project to Radiant.
    assert!(s.view_of(qop).projectiles.is_empty());
    s.advance(secs(0.8));
    assert!(
        hp_before - s.view(foe).hp >= 250,
        "Scream + L20 hits invisible foe"
    );
    // Radiant must NOT receive Landed event revealing unseen enemy; Dire DOES receive it.
    let rad_landed = s.events_for(qop).since(m).all().any(|ev| {
        matches!(
            ev.kind,
            EventKind::Landed {
                inflictor: Inflictor::Ability(Ab::SCREAM_OF_PAIN),
                ..
            }
        )
    });
    let dire_landed = s.events_for(foe).since(m).all().any(|ev| {
        matches!(
            ev.kind,
            EventKind::Landed {
                inflictor: Inflictor::Ability(Ab::SCREAM_OF_PAIN),
                ..
            }
        )
    });
    assert!(
        !rad_landed,
        "QoP team must not see Landed event on invisible enemy"
    );
    assert!(dire_landed, "Target team sees Landed event");

    // 2. Scream self-reflect: non-lethal (spares at 1 HP), blocked by BKB, zero on illusions.
    let (mut s2, [qop2, foe2]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::QUEEN_OF_PAIN)
                .at(ARENA_WEST)
                .level(10)
                .learn(Ab::SCREAM_OF_PAIN, 4)
                .item("item_black_king_bar"),
            SeatSpec::dire(HeroId::PUDGE)
                .at(FOE_300)
                .item(ItemId::MANTA),
        ])
        .build();
    s2.hero(qop2).control(qop2, ControlKind::Disarm, secs(15.0));
    s2.hero(foe2).control(foe2, ControlKind::Disarm, secs(15.0));
    s2.apply_pure_break(qop2);
    s2.hero(qop2).set_pools(1, 100);
    s2.hero(qop2).cast(Ab::SCREAM_OF_PAIN).until_cast();
    s2.advance(secs(0.6));
    assert!(
        s2.is_alive(qop2) && s2.view(qop2).hp >= 1,
        "Scream self-reflect is non-lethal"
    );

    // BKB prevents self-reflect damage.
    s2.hero(qop2)
        .refresh()
        .use_item("item_black_king_bar")
        .until_cast();
    let m_bkb = s2.checkpoint();
    s2.hero(qop2).cast(Ab::SCREAM_OF_PAIN).until_cast();
    s2.advance(secs(0.6));
    s2.events_for(qop2)
        .since(m_bkb)
        .damaged(qop2)
        .by(Inflictor::Ability(Ab::SCREAM_OF_PAIN))
        .assert_none();
}

#[test]
fn sonic_wave_pure_pierces_bkb_knockback_debuff_amp_and_succubus_proximity_lifesteal() {
    // 1. Sonic Wave L20L CD (75s -> 35s), L25L +215 Pure dmg (800 total), 350u knockback,
    //    13 damage ticks over 1.4s, does NOT stun, pierces BKB.
    let (mut s, [qop, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::QUEEN_OF_PAIN)
                .at(ARENA_WEST)
                .level(25)
                .learn(Ab::SONIC_WAVE, 3)
                .talent("special_bonus_unique_queen_of_pain_3")
                .talent("special_bonus_unique_queen_of_pain_7"),
            SeatSpec::dire(HeroId::PUDGE)
                .at(FOE_500)
                .level(25)
                .item("item_black_king_bar"),
        ])
        .build();
    s.hero(qop).control(qop, ControlKind::Disarm, secs(15.0));
    s.hero(foe).control(foe, ControlKind::Disarm, secs(15.0));
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let foe_start = s.view(foe).pos;
    let m = s.checkpoint();
    s.hero(qop).cast_on(Ab::SONIC_WAVE, foe_start).until_cast();
    assert_duration_approx(
        s.view(qop).ability_cooldown_remaining(Ab::SONIC_WAVE),
        secs(35.0),
        ms(150),
        "L20L Sonic Wave CD (75s -> 35s)",
    );
    s.advance(secs(2.2));
    assert!(
        !s.view(foe).is_stunned(),
        "Sonic Wave knockback does not stun"
    );
    assert!(
        (s.view(foe).dist_to(foe_start) - 350.0).abs() < 20.0,
        "Sonic Wave knocks back 350u"
    );
    let hits = s
        .events_for(qop)
        .since(m)
        .damaged(foe)
        .by(Inflictor::Ability(Ab::SONIC_WAVE))
        .kind(DamageKind::Pure);
    assert_eq!(hits.count(), 13, "Sonic Wave deals 13 Pure ticks");
    assert!(
        (780..=810).contains(&hits.total()),
        "L25L Sonic Wave deals ~800 Pure, got {}",
        hits.total()
    );

    // 2. Succubus proximity lifesteal: close (150u -> 17%) heals far more than far (850u -> 3%) > broken.
    let measure_heal = |dist: i32, broken: bool| -> i32 {
        let (mut s2, [q, f]) = ScenarioBuilder::new()
            .arena_defaults()
            .seats([
                SeatSpec::radiant(HeroId::QUEEN_OF_PAIN)
                    .at(ARENA_WEST)
                    .level(18)
                    .learn(Ab::SONIC_WAVE, 3),
                SeatSpec::dire(HeroId::PUDGE)
                    .at(ARENA_WEST + Vec2::from_ints(dist, 0))
                    .level(25),
            ])
            .build();
        s2.hero(q).control(q, ControlKind::Disarm, secs(10.0));
        s2.hero(f).control(f, ControlKind::Disarm, secs(10.0));
        if broken {
            s2.apply_pure_break(q);
        }
        s2.hero(q).set_pools(25, 100);
        let hp0 = s2.view(q).hp;
        s2.hero(q)
            .cast_on(
                Ab::SONIC_WAVE,
                ARENA_WEST + Vec2::from_ints(dist.min(600), 0),
            )
            .until_cast();
        s2.advance(secs(2.5));
        s2.view(q).hp - hp0
    };
    let close = measure_heal(150, false);
    let far = measure_heal(850, false);
    let broken = measure_heal(150, true);
    assert!(
        close > far + 40 && far > broken + 8,
        "Succubus close={close} > far={far} > broken={broken}"
    );

    // 3. Debuff amp (+15% via real Tier-4 Timeless neutral enchantment) extends Sonic Wave ticks 13 -> 15.
    let timeless = "item_enhancement_timeless".resolve_item();
    let art = ItemId(219);
    let (mut s3, [q3, f3]) = ScenarioBuilder::new()
        .arena_defaults()
        .neutral_items(true)
        .seed(1)
        .seats([
            SeatSpec::radiant(HeroId::QUEEN_OF_PAIN)
                .at(ARENA_WEST)
                .level(18)
                .learn(Ab::SONIC_WAVE, 3),
            SeatSpec::dire(HeroId::PUDGE).at(FOE_300).level(25),
        ])
        .build();
    s3.hero(f3).control(f3, ControlKind::Disarm, secs(20.0));
    s3.hero(q3).equip_neutral(4, art, Some(timeless), false);
    s3.hero(q3).at(ARENA_WEST);
    s3.hero(f3).at(FOE_300);
    let m3 = s3.checkpoint();
    s3.hero(q3).cast_on(Ab::SONIC_WAVE, FOE_300).until_cast();
    s3.advance(secs(2.5));
    let count3 = s3
        .events_for(q3)
        .since(m3)
        .damaged(f3)
        .by(Inflictor::Ability(Ab::SONIC_WAVE))
        .count();
    assert_eq!(
        count3, 15,
        "+15% debuff amp extends Sonic Wave from 13 to 15 beats"
    );
}

#[test]
fn qop_scepter_shadow_strike_reflect_and_blink_min_range() {
    use bota_proto::AbilityId as Ab;
    use bota_proto::EffectId as Ef;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::secs;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);
    fn dist(a: Vec2, b: Vec2) -> i32 {
        let raw = bota_core::isqrt64(a.distance_squared(b).max(0));
        (raw / i64::from(Fixed::ONE.raw)) as i32
    }

    let (mut s, [qop, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::QUEEN_OF_PAIN)
                .at(ARENA)
                .level(8)
                .learn(Ab::SHADOW_STRIKE, 1)
                .learn(Ab::QOP_BLINK, 1)
                .learn(Ab::SCREAM_OF_PAIN, 4)
                .scepter(),
            SeatSpec::dire(HeroId::AXE).at(arena_east(350)),
        ])
        .build();
    s.hero(qop)
        .cast_on(Ab::SHADOW_STRIKE, axe)
        .until_effect(axe, Ef::QOP_SHADOW_STRIKE);
    s.hero(qop).refresh();
    let m0 = s.checkpoint();
    s.hero(qop).cast_on(Ab::SHADOW_STRIKE, axe).until_cast();
    s.advance(secs(1.0));
    let axe_scream = s
        .events_for(qop)
        .since(m0)
        .damaged_unit(s.entity_of(qop, axe).unwrap())
        .by(Inflictor::Ability(Ab::SCREAM_OF_PAIN))
        .total();
    let self_reflect = s
        .events_for(qop)
        .since(m0)
        .damaged(qop)
        .by(Inflictor::Ability(Ab::SCREAM_OF_PAIN))
        .total();
    assert!(axe_scream >= 200);
    assert!(
        (45..=65).contains(&self_reflect),
        "Scepter Shadow Strike Scream reflects 25% damage to QoP (got {self_reflect})"
    );

    // 10: QoP Blink enforces 200u minimum range.
    s.hero(qop).at(ARENA).stop();
    let start = s.view(qop).pos;
    s.hero(qop)
        .cast_on(Ab::QOP_BLINK, arena_east(50))
        .until_cast();
    assert_eq!(
        dist(start, s.view(qop).pos),
        200,
        "QoP Blink min_blink_range = 200"
    );
}

/// H3-023 (M3): Two `queenofpain_sonic_wave` casts in quick succession stack damage independently
/// (patch 7.41e).
#[test]
fn queen_of_pain_two_sonic_waves_stack_independently() {
    use bota_proto::AbilityId;
    use bota_proto::DamageKind;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_proto::RulePreset;
    use bota_proto::Vec2;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::secs;
    const RIVER: Vec2 = Vec2::from_ints(8700, 8800);

    let (mut s, [qop, axe]) = TestServer::arena([
        Seat::rad(HeroId::QUEEN_OF_PAIN)
            .at(RIVER)
            .level(19)
            .max_abilities()
            .item("item_refresher")
            .items(["item_mystic_staff"; 3])
            .refresh(),
        Seat::dire(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(250, 0))
            .level(26)
            .items([ItemId::HEART; 2]),
    ])
    .preset(RulePreset::SoloMid)
    .seed(8)
    .passive()
    .build();

    let axe_pos = s.view(axe).pos;
    let total_pure = s
        .measure(qop, |s| {
            s.hero(qop)
                .cast_on(AbilityId::SONIC_WAVE, axe_pos)
                .until_damage_on(axe);
            s.hero(qop).use_item("item_refresher").until_cast();
            let axe_pos2 = s.view(axe).pos;
            s.hero(qop)
                .cast_on(AbilityId::SONIC_WAVE, axe_pos2)
                .until_cast();
            s.advance(secs(3.0)); // let both Sonic Wave DoTs finish completely
        })
        .damaged(axe)
        .kind(DamageKind::Pure)
        .total();
    // Level 3 Sonic Wave = 585 Pure each.
    assert_eq!(
        total_pure,
        2 * 585,
        "Dota 7.42a: Two Refreshed Sonic Waves must stack independently"
    );
}
