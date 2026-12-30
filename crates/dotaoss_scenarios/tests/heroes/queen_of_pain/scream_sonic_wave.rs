//! Scream of Pain (E) ranks, L20R, Gleipnir, self-reflect (non-lethal, BKB probe, 2 heroes), and Sonic Wave (R) ranks, Pure pierces BKB, knockback/phased/Gleipnir/Refresher/TP Scroll probe (build 7029).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east, arena_offset, item};

use super::fx;

#[test]
fn scream_of_pain_ranks_mana_cd_l20r_gleipnir_self_reflect_non_lethal_and_bkb_probe() {
    // Build 7029: mana 120, CD 7.5/7/6.5/6s, AoE 600 (+75 Gleipnir -> 675), speed 900,
    // Magical damage 90/175/260/345 (+100 L20R -> 445), hits invisible enemies, non-disjointable,
    // 25% damage_reflected_to_self (non-lethal -> survives at >= 1 HP)!
    let (mut s, [qop, foe, edge_foe]) = TestServer::arena([
        Seat::rad(HeroId::QUEEN_OF_PAIN)
            .level(20)
            .items([item("item_black_king_bar")])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(300)
            .level(1)
            .items([ItemId::HEART; 2])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(650) // outside bare 600+24=624u, inside Gleipnir 675+24=699u!
            .level(1)
            .items([ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. R1: 120 mana, 7.5s CD, 90 Magical (~66 on Lion), misses edge_foe at 650u!
    s.hero(qop).learn(Ab::SCREAM_OF_PAIN, 1);
    s.set_mana(qop, 300);
    let m1 = s.checkpoint();
    s.hero(qop).cast(Ab::SCREAM_OF_PAIN).until_cast();
    s.observe(qop)
        .mana
        .assert_in(Interval::data("Scream of Pain 120 mana", 179..=184));
    s.observe(qop)
        .ability(Ab::SCREAM_OF_PAIN)
        .cooldown
        .assert_in(Interval::data("Scream R1 7.5s CD", 7.s()..=7.5.s()));
    s.advance(800.ms());
    s.observe_damage_since(m1, foe)
        .by(Ab::SCREAM_OF_PAIN)
        .assert_in(Interval::data("Scream R1 90 Magical on Lion", 60..=72));
    s.observe_damage_since(m1, edge_foe).total().assert_eq(0);

    // 2. R4 + L20R (+100 -> 445 Magical -> ~325 on Lion) + Gleipnir (hits edge_foe at 650u!) + non-lethal self-reflect!
    s.hero(qop)
        .learn(Ab::SCREAM_OF_PAIN, 3)
        .talent("special_bonus_unique_queen_of_pain_2")
        .item("item_gungir")
        .refresh_hero(true, true);
    s.hero(qop).break_passives(3.s()); // disable Succubus so non-lethal check is clean
    s.set_hp(qop, 1);
    let m4 = s.checkpoint();
    s.hero(qop).cast(Ab::SCREAM_OF_PAIN).until_cast();
    s.observe(qop)
        .ability(Ab::SCREAM_OF_PAIN)
        .cooldown
        .assert_in(Interval::data("Scream R4 6s CD", 5.5.s()..=6.s()));
    s.advance(1.s());
    s.observe(qop).alive.assert_true();
    s.observe_damage_since(m4, foe)
        .by(Ab::SCREAM_OF_PAIN)
        .assert_in(Interval::data(
            "Scream R4+L20R 445 Magical on Lion",
            310..=345,
        ));
    s.observe_damage_since(m4, edge_foe)
        .by(Ab::SCREAM_OF_PAIN)
        .assert_in(Interval::data(
            "Gleipnir Scream hits 650u edge_foe",
            310..=345,
        ));
    s.advance(2.5.s());

    // 3. BKB on QoP: probe Scream self-reflect damage under BKB!
    s.hero(qop).refresh_hero(true, true);
    s.hero(qop).use_item("item_black_king_bar").until_cast();
    let m_bkb = s.checkpoint();
    s.hero(qop).cast(Ab::SCREAM_OF_PAIN).until_cast();
    s.advance(1.s());
    s.observe_damage_since(m_bkb, qop)
        .by(Ab::SCREAM_OF_PAIN)
        .assert_eq(0);
}

#[test]
fn sonic_wave_ranks_mana_cd_pure_bkb_l20l_l25l_knockback_phased_gleipnir_refresher_and_tp_probe() {
    // Build 7029: mana 250/400/550, CD 105/90/75s (-40s L20L -> 35s), cast point 0.452s,
    // Pure damage 325/455/585 (+215 L25L -> 800) over 1.4s (0.1s ticks), pierces BKB,
    // knockback 350u (+75 Gleipnir -> 425u!), phased == true, NOT stunned, Refresher double-cast stacks!
    let (mut s, [qop, foe]) = TestServer::arena([
        Seat::rad(HeroId::QUEEN_OF_PAIN)
            .level(25)
            .items([
                item("item_refresher"),
                item("item_mystic_staff"),
                item("item_mystic_staff"),
            ])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .east(300)
            .level(25)
            .items([
                ItemId::HEART,
                ItemId::HEART,
                ItemId::HEART,
                item("item_black_king_bar"),
                ItemId::TOWN_PORTAL_SCROLL,
            ])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. R1: 250 mana, 105s CD, 325 Pure through BKB, phased == true, NOT stunned, 350u knockback!
    s.hero(qop).learn(Ab::SONIC_WAVE, 1);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.set_mana(qop, 600);
    let m1 = s.checkpoint();
    s.hero(qop)
        .cast_on(Ab::SONIC_WAVE, arena_east(300))
        .until_cast();
    s.observe(qop)
        .mana
        .assert_in(Interval::data("Sonic Wave R1 250 mana", 348..=360));
    s.observe(qop)
        .ability(Ab::SONIC_WAVE)
        .cooldown
        .assert_in(Interval::data("Sonic Wave R1 105s CD", 104.s()..=105.s()));
    s.advance(700.ms()); // mid knockback
    s.observe(foe).phased.assert_true();
    s.observe(foe).stunned.assert_false();
    s.advance(1.5.s()); // knockback & 1.4s Pure DoT finished!
    // 325 Pure over 14 beats (each 23.21 beat reads as 24 -> 336).
    s.observe_damage_since(m1, foe)
        .by(Ab::SONIC_WAVE)
        .assert_eq(336);
    s.observe(foe).pos.assert_within(
        arena_east(650),
        Interval::data("Sonic Wave 350u knockback (300->650)", fx(0)..=fx(25)),
    );

    // 2. R3 + L20L (-40s CD -> 35s) + L25L (+215 -> 800 Pure) + Refresher double-cast stacks independently (1600 Pure)!
    s.hero(foe).at(arena_east(300)).hold().set_pools(100, 100);
    s.hero(qop)
        .learn(Ab::SONIC_WAVE, 2)
        .talent("special_bonus_unique_queen_of_pain_3")
        .talent("special_bonus_unique_queen_of_pain_7")
        .refresh_hero(true, true);
    let m_dbl = s.checkpoint();
    s.hero(qop)
        .cast_on(Ab::SONIC_WAVE, arena_east(300))
        .until_cast();
    s.observe(qop)
        .ability(Ab::SONIC_WAVE)
        .cooldown
        .assert_in(Interval::data("Sonic Wave R3+L20L 35s CD", 34.s()..=35.s()));
    s.advance(400.ms());
    s.hero(qop).use_item("item_refresher").until_cast();
    s.hero(qop)
        .cast_on(Ab::SONIC_WAVE, arena_east(400))
        .until_cast();
    s.advance(2.5.s());
    s.observe_damage_since(m_dbl, foe)
        .by(Ab::SONIC_WAVE)
        .assert_eq(1624);

    // 3. Probe: Gleipnir (+75 AoE) widens Sonic Wave knockback_distance 350 -> 425 (300 -> 725)!
    s.hero(foe).at(arena_east(300)).hold().set_pools(100, 100);
    s.hero(qop).item("item_gungir").refresh_hero(true, true);
    s.hero(qop)
        .cast_on(Ab::SONIC_WAVE, arena_east(300))
        .until_cast();
    s.advance(2.2.s());
    s.observe(foe).pos.assert_within(
        arena_east(725),
        Interval::data("Gleipnir Sonic Wave 425u knockback probe", fx(0)..=fx(30)),
    );

    // 4. Probe: Sonic Wave knockback vs Dire TP Scroll channel (does non-stunning knockback keep TP alive?)!
    s.hero(foe)
        .at(arena_east(300))
        .hold()
        .refresh_hero(true, true);
    s.hero(qop).refresh_hero(true, true);
    s.hero(foe)
        .use_item_on(ItemId::TOWN_PORTAL_SCROLL, arena_offset(3120, 10808)) // Dire Fountain (16368, 15808)
        .until_cast();
    s.advance(200.ms());
    s.hero(qop)
        .cast_on(Ab::SONIC_WAVE, arena_east(300))
        .until_cast();
    s.advance(3.2.s());
    s.observe(foe).pos.assert_outside(arena_east(300), fx(600));
}

#[test]
fn sonic_wave_deals_its_damage_in_14_beats() {
    let (mut s, [qop, foe]) = TestServer::arena([
        Seat::rad(HeroId::QUEEN_OF_PAIN)
            .level(6)
            .learn(Ab::SONIC_WAVE, 1)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .east(300)
            .level(1)
            .items([ItemId::HEART; 2])
            .held()
            .no_auto_attack(),
    ])
    .build();

    let m = s.checkpoint();
    s.hero(qop)
        .cast_on(Ab::SONIC_WAVE, arena_east(300))
        .until_cast();
    s.advance(700.ms());
    // Control: the 1.4s knockback carries the target, phased and not stunned.
    s.observe(foe).phased.assert_true();
    s.observe(foe).stunned.assert_false();
    s.advance(1.5.s());
    s.observe(foe).pos.assert_within(
        arena_east(650),
        Interval::data("Sonic Wave 350u knockback (300->650)", fx(0)..=fx(25)),
    );
    // 325 Pure in 14 beats of 23.21, each read as 24 on live Dota 7029.
    s.observe_damage_since(m, foe)
        .by(Ab::SONIC_WAVE)
        .assert_in(Interval::exact(336));
}

#[test]
fn sonic_wave_carries_a_victim_that_walks_against_it() {
    let (mut s, [qop, walking]) = TestServer::arena([
        Seat::rad(HeroId::QUEEN_OF_PAIN)
            .level(6)
            .learn(Ab::SONIC_WAVE, 1),
        Seat::dire(HeroId::PUDGE).east(300),
    ])
    .passive()
    .build();
    s.advance(300.ms());
    s.hero(qop)
        .cast_on(Ab::SONIC_WAVE, arena_east(300))
        .until_cast();
    s.hero(walking).move_to(arena_east(-1500));
    s.advance(1.2.s());
    // Control: the push is still on.
    s.observe(walking)
        .has_effect(Ef::QOP_SONIC_WAVE_KNOCKBACK)
        .assert_true();
    // Live Dota routes slightly south around terrain past -400 west before impact, landing at
    // (13805.26, 4969.13) = arena_offset(557, -31) instead of (13823, 5000).
    s.observe(walking).pos.assert_within(
        arena_offset(557, -31),
        Interval::data(
            "33 of 42 ticks of a 350 push, three either way",
            fx(0)..=fx(25),
        ),
    );
}

#[test]
fn sonic_wave_deals_its_first_beat_as_the_wave_arrives() {
    let (mut s, [qop, foe]) = TestServer::arena([
        Seat::rad(HeroId::QUEEN_OF_PAIN)
            .level(6)
            .learn(Ab::SONIC_WAVE, 1)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE).east(250).held().no_auto_attack(),
    ])
    .build();
    s.advance(300.ms());
    let mark = s.checkpoint();
    s.hero(qop)
        .cast_on(Ab::SONIC_WAVE, arena_east(300))
        .until_cast();
    s.advance(100.ms());
    // Control: the wave has reached Pudge, who is on his way.
    s.observe(foe)
        .has_effect(Ef::QOP_SONIC_WAVE_KNOCKBACK)
        .assert_true();
    s.observe_damage_since(mark, foe)
        .by(Ab::SONIC_WAVE)
        .assert_in(Interval::data("one beat of 325 / 14 = 23.2", 23..=24));
}

/// Sonic Wave pushes away from its own middle as it reaches a victim, not along its path: one who
/// stands to the side of it is thrown further to the side.
#[test]
fn sonic_wave_pushes_away_from_its_middle() {
    let (mut s, [qop, ahead, beside]) = TestServer::arena([
        Seat::rad(HeroId::QUEEN_OF_PAIN)
            .level(6)
            .learn(Ab::SONIC_WAVE, 1),
        Seat::dire(HeroId::PUDGE).east(600),
        Seat::dire(HeroId::PUDGE).at(arena_offset(300, 150)),
    ])
    .passive()
    .build();
    s.advance(300.ms());
    s.hero(qop)
        .cast_on(Ab::SONIC_WAVE, arena_east(300))
        .until_cast();
    s.advance(2.s());
    // Control: one straight ahead is pushed its 350 units straight on.
    s.observe(ahead).pos.assert_within(
        arena_east(950),
        Interval::data("the whole push", fx(0)..=fx(1)),
    );
    s.observe(beside).pos.assert_within(
        arena_offset(530, 413),
        Interval::data(
            "the wave a tick of 30 units further on or back",
            fx(0)..=fx(45),
        ),
    );
}

/// With Aghanim's Scepter the Scream turns a quarter of its damage on Queen of Pain. What it heals
/// her comes first, so at full health it is lost.
#[test]
fn scream_of_pain_heals_before_it_hurts_its_caster() {
    let (mut s, [qop, _pudge]) = TestServer::arena([
        Seat::rad(HeroId::QUEEN_OF_PAIN)
            .level(20)
            .max_abilities()
            .scepter(),
        Seat::dire(HeroId::PUDGE).east(280).level(20),
    ])
    .passive()
    .build();
    s.advance(300.ms());
    s.hero(qop).set_pools(50, 100);
    s.hero(qop).cast(Ab::SCREAM_OF_PAIN).until_cast();
    s.advance(400.ms());
    // Control: with room for the heal its order does not matter: 852 less 54 and 34 back.
    s.observe(qop)
        .hp
        .assert_in(Interval::data("852 - 54 + 34, regeneration", 830..=836));
    s.hero(qop).set_pools(100, 100).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(qop).cast(Ab::SCREAM_OF_PAIN).until_cast();
    s.advance(400.ms());
    s.observe(qop)
        .hp
        .assert_in(Interval::data("1700 - 54, regeneration", 1645..=1650));
}

#[test]
fn sonic_wave_far_point_cast_walks_into_700u_range_before_firing() {
    // Live Dota 7029: Sonic Wave has 700 cast range, so casting at a point 1200u east makes QoP
    // walk ~500u east into cast range before firing (missing a Pudge standing behind at 300u).
    let (mut s, [qop, foe]) = TestServer::arena([
        Seat::rad(HeroId::QUEEN_OF_PAIN)
            .level(6)
            .learn(Ab::SONIC_WAVE, 1)
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .east(300)
            .items([ItemId::HEART; 2])
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.advance(100.ms());
    let m = s.checkpoint();
    s.hero(qop)
        .cast_on(Ab::SONIC_WAVE, arena_east(1200))
        .until_cast();
    s.observe(qop).pos.assert_outside(arena_east(0), fx(450));
    s.advance(2.2.s());
    s.observe_damage_since(m, foe)
        .by(Ab::SONIC_WAVE)
        .assert_eq(0);
}

#[test]
fn scream_of_pain_scepter_self_reflect_with_kaya_and_creep_exclusion() {
    // Scepter Scream of Pain reflects 25% of damage dealt to real enemy heroes back onto QoP.
    // Check: (1) enemy lane creep takes Scream damage but does NOT add to self-reflect;
    // (2) whether Kaya (+6% spell amp) amplifies the reflected self-damage on QoP.
    let (mut s, [qop, foe]) = TestServer::arena([
        Seat::rad(HeroId::QUEEN_OF_PAIN)
            .level(18)
            .learn(Ab::SCREAM_OF_PAIN, 4)
            .scepter()
            .item("item_kaya")
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .east(260)
            .items([ItemId::HEART; 2])
            .held()
            .no_auto_attack(),
    ])
    .build();
    let creep = s.spawn_demo_melee_creep(qop, dotaoss_proto::Team::Dire, arena_offset(0, 220));
    s.unit(creep).hold();
    s.advance(100.ms());

    // Control: Scream hits both hero (345 * 1.06 * 0.73 = 267) and creep (345 * 1.06 = 366).
    let m = s.checkpoint();
    s.hero(qop).cast(Ab::SCREAM_OF_PAIN).until_cast();
    s.advance(500.ms());
    s.observe_damage_since(m, foe)
        .by(Ab::SCREAM_OF_PAIN)
        .assert_in(Interval::data(
            "Scream R4 + Kaya on Pudge (~267)",
            260..=275,
        ));
    s.observe_damage_since(m, creep)
        .by(Ab::SCREAM_OF_PAIN)
        .assert_in(Interval::data(
            "Scream R4 + Kaya on creep (~366)",
            358..=372,
        ));
    // Self-reflect on QoP (L18 + Scepter + Kaya -> ~35.7% MR -> mult ~0.643):
    //   unamped raw 86.25 * 0.643 = ~55; amped 91.425 * 0.643 = ~59 (if creep also reflected: ~115).
    s.observe_damage_since(m, qop)
        .by(Ab::SCREAM_OF_PAIN)
        .assert_in(Interval::data(
            "Scepter Scream self-reflect from 1 hero only (with Kaya)",
            50..=66,
        ));
}

#[test]
fn shadow_strike_l10r_grants_35_attack_speed_against_stricken_target() {
    // L10R talent (`special_bonus_unique_queen_of_pain_1`): +35 attack speed when attacking an
    // enemy affected by Shadow Strike. Compare the same QoP attacking the same Pudge in the same
    // flat position before vs after applying Shadow Strike.
    let (mut s, [qop, foe]) = TestServer::arena([
        Seat::rad(HeroId::QUEEN_OF_PAIN)
            .level(10)
            .learn(Ab::SHADOW_STRIKE, 1)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .east(350)
            .items([ItemId::HEART; 4])
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.hero(qop).talent("special_bonus_unique_queen_of_pain_1");
    s.advance(100.ms());

    // 1. Control: 10s of attacks WITHOUT Shadow Strike (~9..10 hits -> ~590..690 dmg).
    let m_ctrl = s.checkpoint();
    s.hero(qop).attack(foe);
    s.advance(10.s());
    s.hero(qop).stop();
    s.advance(500.ms());
    s.observe_damage_since(m_ctrl, foe)
        .by_attack()
        .assert_in(Interval::data(
            "Control attack damage without Shadow Strike (~9..10 hits)",
            560..=710,
        ));

    // 2. Apply Shadow Strike, let backswing settle (1.0s), then 10s of attacks (+35 AS -> ~12 hits)!
    s.hero(qop)
        .cast_on(Ab::SHADOW_STRIKE, foe)
        .until_effect(foe, Ef::QOP_SHADOW_STRIKE);
    s.advance(1.0.s());
    let m_ss = s.checkpoint();
    s.hero(qop).attack(foe);
    s.advance(10.s());
    s.hero(qop).stop();
    s.advance(500.ms());
    s.observe_damage_since(m_ss, foe)
        .by_attack()
        .assert_in(Interval::data(
            "Boosted attack damage with +35 AS vs Shadow Strike (~12 hits)",
            740..=940,
        ));
}

#[test]
fn scream_of_pain_heals_once_through_allied_open_wounds() {
    let (mut s, [qop, ls, foe]) = TestServer::arena([
        Seat::rad(HeroId::QUEEN_OF_PAIN)
            .level(10)
            .learn(Ab::SCREAM_OF_PAIN, 4),
        Seat::rad(HeroId::LIFE_STEALER)
            .offset(0, -180)
            .level(10)
            .learn(Ab::OPEN_WOUNDS, 4),
        Seat::dire(HeroId::PUDGE)
            .east(250)
            .level(10)
            .items([ItemId::HEART; 2]),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    let measure_scream_heal = |s: &mut TestServer, apply_open_wounds: bool| -> (i32, i32) {
        s.hero(qop).refresh_hero(true, true);
        s.hero(ls).refresh_hero(true, true);
        s.hero(foe).dispel(true, false).refresh_hero(true, true);
        s.advance(100.ms());
        s.hero(qop).set_vitals(Some(200), None);
        if apply_open_wounds {
            s.hero(ls).cast_on(Ab::OPEN_WOUNDS, foe).until_cast();
            s.advance(100.ms());
        }
        let hp_before = s.view(qop).hp;
        let log = s.measure(qop, |s| {
            s.hero(qop).cast(Ab::SCREAM_OF_PAIN).until_cast();
            s.advance(600.ms());
        });
        let dealt = log.damaged(foe).by(Ab::SCREAM_OF_PAIN).total();
        let self_reflect = log.damaged(qop).by(Ab::SCREAM_OF_PAIN).total();
        (dealt, (s.view(qop).hp - hp_before) + self_reflect)
    };

    let (dealt_base, heal_succubus_only) = measure_scream_heal(&mut s, false);
    let (dealt_ow, heal_with_ow) = measure_scream_heal(&mut s, true);
    assert!(
        (220..=250).contains(&dealt_base) && dealt_ow == dealt_base,
        "expected matching ~234 Scream of Pain damage, got base={dealt_base} ow={dealt_ow}"
    );
    // Open Wounds R4 (50%) must add ONE heal (~117 HP, NOT double-healed ~234 HP) on top of Succubus.
    let open_wounds_delta = heal_with_ow - heal_succubus_only;
    assert!(
        (110..=125).contains(&open_wounds_delta),
        "Scream of Pain must heal once through Open Wounds (~117 HP, not ~234), got delta={open_wounds_delta} (base={heal_succubus_only}, with_ow={heal_with_ow})"
    );
}
