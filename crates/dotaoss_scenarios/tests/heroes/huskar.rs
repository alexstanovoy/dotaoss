//! Black-box causal end-to-end tests for Huskar (`npc_dota_hero_huskar`, Dota 7.42a).

use dotaoss_proto::{
    AbilityId as Ab, DamageKind, EffectId as Ef, Fixed, HeroId, ItemId, RejectReason, StatusFlags,
    TalentSlot, UnitKind, Vec2,
};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Seat, SeatHandle, TestServer, arena_east, arena_offset, dist_units,
};

fn huskar_duel(
    lvl: u8,
    skills: &[(Ab, u8)],
    foe: HeroId,
    dx: i32,
) -> (TestServer, [SeatHandle; 2]) {
    TestServer::arena([
        Seat::rad(HeroId::HUSKAR).level(lvl).skills(skills),
        Seat::dire(foe).east(dx).passive(),
    ])
    .build()
}

fn drop_hp(s: &mut TestServer, hero: SeatHandle, mut rem: i32) {
    while rem > 0 {
        let chunk = rem.min(900) as u16;
        s.hero(hero).damage(chunk, DamageKind::Pure);
        rem -= i32::from(chunk);
    }
}

#[test]
fn huskar_stats_and_blood_magic_zero_mana_non_lethal_hp_cost() {
    let (mut s, [huskar, foe]) = huskar_duel(1, &[], HeroId::PUDGE, 500);
    s.hero(huskar).disarm_self(30.s());
    let st = s.view(huskar);
    assert_eq!(st.attributes.strength, Fixed::from_int(22));
    assert_eq!(st.attributes.agility, Fixed::from_int(10));
    assert_eq!(st.attributes.intelligence, Fixed::from_int(18));
    assert_eq!(st.move_speed, Fixed::from_int(290));
    assert_eq!(st.max_mana, 0, "Blood Magic sets Huskar max_mana to 0");

    // Huskar uses Dagon (120 mana cost) at 0 mana -> 87 Magical self-damage, 292 to L1 Pudge.
    s.hero(huskar).item(ItemId::DAGON);
    let log = s.measure(huskar, |s| {
        s.hero(huskar).use_item_on(ItemId::DAGON, foe).until_cast();
        s.advance(100.ms());
    });
    assert_eq!(log.damaged(foe).total(), 292);
    assert_eq!(log.damaged(huskar).total(), 87);

    // Blood Magic self-damage is non-lethal: drop to ~10 HP, cast Dagon -> survives >= 1 HP.
    s.hero(huskar).refresh();
    let drop_amt = (s.view(huskar).hp - 10).max(1);
    drop_hp(&mut s, huskar, drop_amt);
    s.hero(huskar).use_item_on(ItemId::DAGON, foe).until_cast();
    s.advance(150.ms());
    assert!(s.view(huskar).hp >= 1, "Blood Magic must never be lethal");
}

#[test]
fn inner_fire_hp_cost_damage_silence_not_disarm_knockback_and_742_bkb() {
    let (mut s, [huskar, foe]) = TestServer::arena([
        Seat::rad(HeroId::HUSKAR)
            .level(10)
            .learn(Ab::INNER_FIRE, 4)
            .passive(),
        Seat::dire(HeroId::PUDGE).east(200),
    ])
    .build();
    // Let brief disarm expire so we verify Inner Fire itself does NOT disarm.
    s.hero(foe).disarm_self(1.s());
    s.advance(1.1.s());
    s.hero(foe).at(arena_east(200)).stop();

    let foe_pos0 = s.view(foe).pos;
    let log = s.measure(huskar, |s| {
        s.hero(huskar).cast(Ab::INNER_FIRE).until_cast();
        s.advance(0.6.s());
    });
    assert_eq!(log.damaged(huskar).total(), 110);
    assert_eq!(log.damaged(foe).total(), 234);
    s.expect_effect(foe, Ef::HUSKAR_INNER_FIRE_DISARM);
    s.expect_status(foe, StatusFlags::SILENCED);
    s.expect_no_status(foe, StatusFlags::DISARMED);
    assert_ne!(s.view(foe).pos, foe_pos0);

    // 7.42 BKB: Magical damage still hits while silence and knockback are blocked.
    s.wait_effect_end(foe, Ef::HUSKAR_INNER_FIRE_DISARM);
    s.hero(foe)
        .disarm_self(15.s())
        .root_self(15.s())
        .at(arena_east(200));
    s.activate_bkb(foe);
    s.hero(huskar).refresh();
    let (bkb_pos, hp_bkb0) = (s.view(foe).pos, s.view(foe).hp);
    s.hero(huskar).cast(Ab::INNER_FIRE).until_cast();
    s.advance(0.6.s());
    assert!(s.view(foe).hp < hp_bkb0);
    s.expect_no_status(foe, StatusFlags::SILENCED);
    assert_eq!(s.view(foe).pos, bkb_pos);
}

#[test]
fn burning_spear_autocast_stacking_dot_manual_cooldown_and_bkb() {
    let (mut s, [huskar, foe]) = huskar_duel(25, &[(Ab::BURNING_SPEAR, 4)], HeroId::PUDGE, 350);
    s.hero(foe).level(20);
    s.hero(huskar).toggle_auto(Ab::BURNING_SPEAR);
    s.advance(50.ms());

    let hp_caster0 = s.view(huskar).hp;
    s.hero(huskar).attack(foe);
    s.advance(2.6.s());
    s.hero(huskar).stop();
    assert!(s.view(huskar).hp < hp_caster0);
    s.expect_effect(foe, Ef::HUSKAR_BURNING_SPEAR);
    assert!(
        s.view(foe)
            .effect_stacks(Ef::HUSKAR_BURNING_SPEAR)
            .unwrap_or(0)
            >= 2
    );

    // Periodic Magical burn continues after stopping attacks.
    let mark_dot = s.checkpoint();
    s.advance(2.s());
    s.expect_damaged_by(huskar, mark_dot, foe, Ab::BURNING_SPEAR);

    // 7.42 BKB: manual Burning Spear attaches a stack and burns through BKB.
    s.wait_for_effect_end(foe, Ef::HUSKAR_BURNING_SPEAR, 9.s());
    s.hero(huskar).toggle_auto(Ab::BURNING_SPEAR);
    s.advance(50.ms());
    s.activate_bkb(foe);
    let mark_bkb = s.checkpoint();
    s.hero(huskar).cast_on(Ab::BURNING_SPEAR, foe).until_cast();
    s.advance(1.8.s());
    s.expect_damaged_by(huskar, mark_bkb, foe, Ab::BURNING_SPEAR);
}

#[test]
fn berserkers_blood_scaling_l20_talent_and_break() {
    let (mut s, [huskar, _]) =
        huskar_duel(20, &[(Ab::BERSERKERS_BLOOD, 4)], HeroId::SHADOW_DEMON, 400);
    s.hero(huskar).disarm_self(30.s());

    let (full_as, full_regen) = (s.view(huskar).attack_speed, s.view(huskar).hp_regen);
    assert_eq!(s.view(huskar).magic_resist, Fixed::from_ratio(2725, 10_000));

    // Drop to <=10% HP -> max Berserker's Blood: +320 AS, ~49.08% MR, +70% STR HP regen.
    let drop_amt = (s.view(huskar).max_hp * 92) / 100;
    drop_hp(&mut s, huskar, drop_amt);
    s.advance(50.ms());
    let v = s.view(huskar);
    let (low_as, low_mr, low_regen) = (v.attack_speed, v.magic_resist, v.hp_regen);
    assert_eq!(low_as - full_as, 320);
    // Berserker’s Blood blocks 30% of the remaining damage.
    assert_eq!(
        low_mr,
        Fixed::from_ratio(10_000 - (10_000 - 2725) * 70 / 100, 10000)
    );
    assert!(low_regen > full_regen + Fixed::from_int(50));

    // L20R talent: +30% STR HP regen.
    let drop_more = (s.view(huskar).hp - 100).clamp(1, 900);
    drop_hp(&mut s, huskar, drop_more);
    s.hero(huskar).talent(TalentSlot(5));
    s.advance(50.ms());
    assert!(s.view(huskar).hp_regen > low_regen + Fixed::from_int(20));

    // Without Shard, activating Berserker's Blood is rejected.
    s.hero(huskar)
        .try_cast(Ab::BERSERKERS_BLOOD)
        .expect_rejected(RejectReason::NotCastable);

    // Break disables Berserker's Blood bonuses.
    let drop_brk = (s.view(huskar).hp - 100).clamp(1, 900);
    drop_hp(&mut s, huskar, drop_brk);
    s.hero(huskar).break_passives(5.s());
    s.expect_status(huskar, StatusFlags::BROKEN);
    assert_eq!(s.view(huskar).attack_speed, full_as);
}

#[test]
fn berserkers_blood_shard_cauterize_dispel_and_bonus_heal() {
    let run_cauterize = |with_debuff: bool| {
        let (mut s, [h, grim]) =
            huskar_duel(20, &[(Ab::BERSERKERS_BLOOD, 4)], HeroId::GRIMSTROKE, 350);
        s.hero(h).shard().disarm_self(30.s());
        s.hero(grim).level(7).learn(Ab::STROKE_OF_FATE, 4);
        if with_debuff {
            s.hero(grim)
                .cast_on(Ab::STROKE_OF_FATE, ARENA_WEST)
                .until_effect(h, Ef::STROKE_OF_FATE_SLOW);
            s.hero(h).refresh();
        }
        let half_drop = (s.view(h).hp / 2).clamp(1, 950);
        drop_hp(&mut s, h, half_drop);
        let hp_pre = s.view(h).hp;
        s.hero(h)
            .cast(Ab::BERSERKERS_BLOOD)
            .until_effect(h, Ef::HUSKAR_BERSERKERS_BLOOD_SHARD);
        assert!(s.view(h).hp < hp_pre, "Cauterize pays 30% current HP");
        if with_debuff {
            s.expect_no_effect(h, Ef::STROKE_OF_FATE_SLOW);
        }
        s.measure(h, |s| s.advance(3.3.s()))
            .heals()
            .by(Ab::BERSERKERS_BLOOD)
            .total()
    };
    let (heal_zero, heal_one) = (run_cauterize(false), run_cauterize(true));
    assert!(
        heal_zero > 150,
        "0-debuff Cauterize heals consumed HP ({heal_zero})"
    );
    assert!(
        heal_one > heal_zero + 80,
        "dispel adds bonus heal ({heal_zero} vs {heal_one})"
    );
}

#[test]
fn life_break_dispel_scepter_range_taunt_bkb_pierce_and_cd_talent() {
    let (mut s, [huskar, grim, foe]) = TestServer::arena([
        Seat::rad(HeroId::HUSKAR)
            .level(25)
            .learn(Ab::LIFE_BREAK, 3)
            .talent(TalentSlot(4)) // L20L -5s Life Break CD (11s -> 6s)
            .scepter(),
        Seat::dire(HeroId::GRIMSTROKE)
            .offset(0, 300)
            .level(7)
            .learn(Ab::STROKE_OF_FATE, 4),
        Seat::dire(HeroId::PUDGE).east(780),
    ])
    .passive()
    .build();

    s.hero(grim)
        .cast_on(Ab::STROKE_OF_FATE, ARENA_WEST)
        .until_effect(huskar, Ef::STROKE_OF_FATE_SLOW);
    s.activate_bkb(foe);
    let (hp_h0, hp_f0) = (s.view(huskar).hp, s.view(foe).hp);
    assert_eq!(s.view(foe).attack_speed, 113);

    s.hero(huskar).cast_on(Ab::LIFE_BREAK, foe).until_cast();
    // On the 30 Hz tick grid the duration is exact.
    assert_eq!(
        s.view(huskar).ability_cooldown_remaining(Ab::LIFE_BREAK),
        6.s(),
        "L20L -5s Life Break L3 CD must be 6s"
    );
    s.expect_no_effect(huskar, Ef::STROKE_OF_FATE_SLOW);
    s.wait_effect(foe, Ef::HUSKAR_LIFE_BREAK_SLOW);
    assert!(s.view(foe).hp < hp_f0 && s.view(huskar).hp < hp_h0);
    assert_eq!(s.view(foe).attack_speed, 20);
    s.expect_effect(foe, Ef::HUSKAR_LIFE_BREAK_TAUNT);
    s.expect_status(foe, StatusFlags::TAUNTED);
}

#[test]
fn life_break_reflected_by_lotus_orb() {
    let (mut s, [huskar, foe]) = huskar_duel(25, &[(Ab::LIFE_BREAK, 3)], HeroId::PUDGE, 450);
    s.hero(huskar).disarm_self(20.s());
    s.activate_lotus(foe);
    let mark = s.checkpoint();
    s.hero(huskar).cast_on(Ab::LIFE_BREAK, foe).until_cast();
    s.advance(2.5.s());
    s.expect_damaged_by(huskar, mark, foe, Ab::LIFE_BREAK);
    s.expect_damaged_by(huskar, mark, huskar, Ab::LIFE_BREAK);
    s.expect_no_effect(huskar, Ef::HUSKAR_LIFE_BREAK_CHARGE);
    s.expect_no_effect(foe, Ef::HUSKAR_LIFE_BREAK_CHARGE);
}

#[test]
fn life_break_leap_cancelled_only_by_immunity_piercing_disable() {
    // 1. Immunity-piercing disable (Bane Fiend's Grip) stops leap mid-flight.
    let (mut s1, [huskar1, bane]) = huskar_duel(18, &[(Ab::LIFE_BREAK, 3)], HeroId::BANE, 540);
    s1.hero(bane).level(6).learn(Ab::FIENDS_GRIP, 1);
    s1.hero(huskar1)
        .cast_on(Ab::LIFE_BREAK, bane)
        .until_effect(huskar1, Ef::HUSKAR_LIFE_BREAK_CHARGE);
    s1.hero(bane).cast_on(Ab::FIENDS_GRIP, huskar1).until_cast();
    s1.advance(1.2.s());
    s1.expect_no_effect(huskar1, Ef::HUSKAR_LIFE_BREAK_CHARGE);
    s1.expect_no_effect(bane, Ef::HUSKAR_LIFE_BREAK_SLOW);

    // 2. Non-piercing stun (Sven Storm Bolt) does not interrupt Life Break leap.
    let (mut s2, [huskar2, sven]) = huskar_duel(18, &[(Ab::LIFE_BREAK, 3)], HeroId::SVEN, 540);
    s2.hero(sven).level(7).learn(Ab::STORM_BOLT, 4);
    s2.hero(sven).cast_on(Ab::STORM_BOLT, huskar2).until_cast();
    s2.hero(huskar2)
        .cast_on(Ab::LIFE_BREAK, sven)
        .until_effect(sven, Ef::HUSKAR_LIFE_BREAK_SLOW);
}

#[test]
fn life_break_leap_locks_out_move_attack_and_burning_spear() {
    let (mut s, [huskar, foe]) = huskar_duel(
        18,
        &[(Ab::BURNING_SPEAR, 4), (Ab::LIFE_BREAK, 3)],
        HeroId::PUDGE,
        540,
    );
    s.hero(foe).root_self(15.s()).at(arena_east(540));
    let line_y = s.view(huskar).pos.y;
    s.hero(huskar).cast_on(Ab::LIFE_BREAK, foe).until_cast();
    let mark = s.checkpoint();
    s.hero(huskar).move_to(arena_offset(0, 2000));
    s.advance(100.ms());
    assert_eq!(s.view(huskar).pos.y, line_y);
    s.hero(huskar).attack(foe);
    s.advance(100.ms());
    s.hero(huskar).cast_on(Ab::BURNING_SPEAR, foe);
    let violated = s.observe_until(
        "Life Break leap finishes cleanly",
        |s| {
            s.view(huskar).has_effect(Ef::HUSKAR_LIFE_BREAK_CHARGE)
                && (s.view(huskar).pos.y != line_y
                    || s.events_for(huskar).since(mark).attack_launched().any())
        },
        |s| !s.view(huskar).has_effect(Ef::HUSKAR_LIFE_BREAK_CHARGE),
    );
    assert!(
        !violated,
        "Huskar must not drift or attack/Burning Spear mid-leap"
    );
    s.expect_effect(foe, Ef::HUSKAR_LIFE_BREAK_SLOW);
}

#[test]
fn huskar_inner_fire_knocks_nearby_enemies_to_four_hundred_units() {
    let (mut s, [huskar, axe]) = TestServer::arena([
        Seat::rad(HeroId::HUSKAR)
            .level(18)
            .max_abilities()
            .passive(),
        Seat::dire(HeroId::AXE).east(200).no_auto_attack(),
    ])
    .build();
    s.hero(huskar).root_self(10.s());
    let origin = s.view(huskar).pos;
    s.hero(huskar).cast(Ab::INNER_FIRE).until_cast();
    s.advance(1.5.s());
    s.expect_status(axe, StatusFlags::SILENCED);
    let d = dist_units(origin, s.view(axe).pos);
    assert_eq!(d, 400);
}

#[test]
fn huskar_inner_fire_min_knockback_and_life_break_linkens() {
    let (mut s, [huskar, axe]) = huskar_duel(
        6,
        &[(Ab::INNER_FIRE, 1), (Ab::LIFE_BREAK, 1)],
        HeroId::AXE,
        450,
    );
    s.hero(axe).item(ItemId::LINKENS_SPHERE);

    // 1. Inner Fire knocks enemy at 450u back by exact 25u.
    let before = s.view(axe).pos;
    s.hero(huskar).cast(Ab::INNER_FIRE).until_cast();
    s.advance(1.3.s());
    s.expect_effect(axe, Ef::HUSKAR_INNER_FIRE_DISARM);
    assert_eq!(dist_units(before, s.view(axe).pos), 25);

    // 2. Dota 7.42a: Life Break triggers Linken's Sphere on impact (Huskar leaps, impact is blocked).
    s.hero(axe).at(arena_east(500)).stop();
    let h_start = s.view(huskar).pos;
    let mark = s.checkpoint();
    s.hero(huskar)
        .cast_on(Ab::LIFE_BREAK, axe)
        .until_effect(huskar, Ef::HUSKAR_LIFE_BREAK_CHARGE);
    assert!(s.view(axe).item_ready(ItemId::LINKENS_SPHERE));
    s.wait_effect_end(huskar, Ef::HUSKAR_LIFE_BREAK_CHARGE);
    assert!(dist_units(h_start, s.view(huskar).pos) > 300);
    assert!(!s.view(axe).item_ready(ItemId::LINKENS_SPHERE));
    s.expect_no_effect(axe, Ef::HUSKAR_LIFE_BREAK_SLOW);
    s.events_for(huskar)
        .since(mark)
        .damaged(axe)
        .by_ability(Ab::LIFE_BREAK)
        .assert_none();
}

#[test]
fn huskar_life_break_leaps_onto_roshan_for_zero_damage() {
    let (mut s, [huskar, _]) = TestServer::arena([
        Seat::rad(HeroId::HUSKAR)
            .level(6)
            .learn(Ab::LIFE_BREAK, 1)
            .item(ItemId::DAGON),
        Seat::dire(HeroId::AXE).east(900),
    ])
    .with_spectator()
    .build();
    s.start_game();
    let rpos = s
        .full_view()
        .units()
        .find(|u| u.kind == UnitKind::Roshan)
        .expect("Roshan")
        .pos;
    s.hero(huskar).at(rpos - Vec2::from_ints(350, 0)).stop();
    s.advance(100.ms());
    let roshan = s.require_unit(huskar, |u| u.kind == UnitKind::Roshan);
    // Pop Roshan's passive Spell Block with Dagon first, then Life Break leaps and deals 0 damage.
    s.hero(huskar)
        .use_item_on(ItemId::DAGON, roshan)
        .until_cast();
    s.advance(200.ms());
    s.hero(huskar).refresh();
    let hp0 = s.unit_view(roshan).hp;
    let dmg = s
        .measure(huskar, |s| {
            s.hero(huskar)
                .cast_on(Ab::LIFE_BREAK, roshan)
                .until_effect(huskar, Ef::HUSKAR_LIFE_BREAK_CHARGE);
            s.wait_effect(roshan, Ef::HUSKAR_LIFE_BREAK_SLOW);
        })
        .damaged_unit(roshan.id())
        .by_ability(Ab::LIFE_BREAK)
        .total();
    assert_eq!(dmg, 0, "Life Break deals 0 damage to Roshan");
    assert!(s.unit_view(roshan).hp >= hp0);
}

#[test]
fn huskar_cauterize_health_cost_is_reduced_by_magic_resistance() {
    let (mut s, [huskar, _]) = TestServer::arena([
        Seat::rad(HeroId::HUSKAR)
            .level(15)
            .learn(Ab::BERSERKERS_BLOOD, 4)
            .shard()
            .items([ItemId::CLOAK; 2]),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .immortal_heroes(true)
    .build();

    let hp_before = s.view(huskar).hp;
    s.hero(huskar).cast(Ab::BERSERKERS_BLOOD).until_cast();
    let spent = hp_before - s.view(huskar).hp;
    let raw_30pct = hp_before * 30 / 100;
    assert!(
        spent < raw_30pct * 80 / 100,
        "spent={spent}, raw={raw_30pct}"
    );
}

#[test]
fn huskar_inner_fire_health_cost_not_amplified_by_spell_amp() {
    let (mut s, [huskar, _]) = TestServer::arena([
        Seat::rad(HeroId::HUSKAR)
            .level(15)
            .learn(Ab::INNER_FIRE, 4)
            .refresh(),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .immortal_heroes(true)
    .build();

    let hp0 = s.view(huskar).hp;
    s.hero(huskar).cast(Ab::INNER_FIRE).until_cast();
    let spent_plain = hp0 - s.view(huskar).hp;

    s.hero(huskar).item(ItemId::KAYA).refresh();
    let hp1 = s.view(huskar).hp;
    s.hero(huskar).cast(Ab::INNER_FIRE).until_cast();
    assert!(hp1 - s.view(huskar).hp <= spent_plain);
}

#[test]
fn huskar_berserkers_blood_nonlinear_scaling_at_75_and_50_hp() {
    let (mut s, [huskar, lion]) = TestServer::arena([
        Seat::rad(HeroId::HUSKAR)
            .level(20)
            .learn(Ab::BERSERKERS_BLOOD, 4)
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(300)
            .level(15)
            .no_auto_attack(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    // Lower Lv20 Huskar (~2100 max HP) to ~75% HP via Pure hit.
    s.hero(lion).hit(huskar, 520, DamageKind::Pure);
    s.advance(0.1.s());
    let hp_before = s.observe(huskar).hp;
    s.hero(lion).hit(huskar, 400, DamageKind::Magical);
    s.advance(0.1.s());
    // Non-linear ratio^1.85 curve (~29.3% MR): 283 damage minus ~4 HP regen over 0.1s = 279.
    (hp_before - s.observe(huskar).hp).assert_eq(279);
}

/// Dota 7.42a sets phased during Inner Fire knockback. `DotaOSS` omits that state.
/// `crates/dotaoss_server/src/game/systems/huskar.rs:110` uses the generic linear push on the victim.
/// Bug class: forced-movement state.
#[test]
fn dotaoss_bug_inner_fire_phases_knocked_back_enemy() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [huskar, sven]) = TestServer::arena([
        Seat::rad(HeroId::HUSKAR)
            .level(8)
            .learn(Ab::INNER_FIRE, 4)
            .passive(),
        Seat::dire(HeroId::SVEN).east(140).passive(),
    ])
    .build();
    s.hero(huskar).cast(Ab::INNER_FIRE).until_cast();
    s.advance(100.ms());
    s.observe(sven).phased.assert_true();
}

/// Dota 7.42a starts attacking the Life Break target after Huskar lands. `DotaOSS` finishes
/// the leap at `crates/dotaoss_server/src/game/systems/huskar.rs:512` without an attack follow-up.
/// Bug class: attack order after forced movement.
#[test]
fn dotaoss_bug_life_break_starts_attacking_on_landing() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [huskar, axe]) = TestServer::arena([
        Seat::rad(HeroId::HUSKAR)
            .level(15)
            .hp(120)
            .learn(Ab::LIFE_BREAK, 2)
            .learn(Ab::BERSERKERS_BLOOD, 4)
            .passive(),
        Seat::dire(HeroId::AXE).east(260).level(15).passive(),
    ])
    .build();
    s.hero(huskar)
        .cast_on(Ab::LIFE_BREAK, axe)
        .until_damage_on(axe);
    let hp_at_landing = s.observe(axe).hp;
    s.advance(850.ms());
    (hp_at_landing - s.observe(axe).hp).assert_gt(0);
}

/// Dota disarms Huskar during Life Break's leap. The leap modifier in
/// `crates/dotaoss_server/src/game/systems/huskar.rs:372` leaves the disarm flag clear.
#[test]
fn dotaoss_bug_life_break_disarms_huskar_in_flight() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [huskar, sven]) = TestServer::arena([
        Seat::rad(HeroId::HUSKAR)
            .level(6)
            .learn(Ab::LIFE_BREAK, 1)
            .passive(),
        Seat::dire(HeroId::SVEN).east(500).passive(),
    ])
    .build();
    s.hero(huskar).cast_on(Ab::LIFE_BREAK, sven).until_cast();
    s.advance(100.ms());
    s.observe(huskar).debuff_immune.assert_true();
    s.observe(huskar).disarmed.assert_true();
}
