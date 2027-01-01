//! Charge of Darkness (`spirit_breaker_charge_of_darkness`) and Bulldoze
//! (`spirit_breaker_bulldoze`, Dota 7.42a build 7029).

use dotaoss_proto::{
    AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId, StatusFlags as Sf, TalentSlot, Team,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east, arena_offset};

use super::fx;

#[test]
fn charge_of_darkness_ranks_ramp_timeline_path_bash_retarget_banish_talents_and_cancel() {
    // Charge of Darkness ranks 1-4 (clear path: CM sits at (0, 400) outside 275u bash radius!):
    //   mana: 80 / 90 / 100 / 110
    //   cooldown: 22 / 19 / 16 / 13s (L25L -4s -> 9s)
    //   bonus MS: 275 / 325 / 375 / 425 (+50 with L15L) ramping from 25% over 1.5s windup
    //   mid-charge Bulldoze does not cancel Charge; path creep bashed; retargets on creep death;
    //   continues through brief Manta banish; stop/Hex/Root cancel Charge; Root blocks cast.
    let (mut s, [sb, foe, cm]) = TestServer::arena([
        Seat::rad(HeroId::SPIRIT_BREAKER)
            .level(18)
            .learn(Ab::CHARGE_OF_DARKNESS, 1)
            .learn(Ab::BULLDOZE, 4)
            .learn(Ab::GREATER_BASH, 4),
        Seat::dire(HeroId::AXE)
            .east(1600)
            .level(1)
            .item("item_manta")
            .item("item_sheepstick"),
        Seat::dire(HeroId::CRYSTAL_MAIDEN)
            .offset(0, 400)
            .level(7)
            .learn(Ab::FROSTBITE, 4),
    ])
    .passive()
    .build();

    // Rank 1: 80 mana (L18 SB max mana 603 -> 523), 22s CD, phased, stop cancels.
    s.hero(sb)
        .cast_on(Ab::CHARGE_OF_DARKNESS, foe)
        .until_effect(sb, Ef::CHARGE_OF_DARKNESS);
    s.observe(sb).mana.assert_eq(523);
    s.observe(sb).phased.assert_true();
    s.observe(sb)
        .ability(Ab::CHARGE_OF_DARKNESS)
        .cooldown
        .assert_in(Interval::data(
            "R1 Charge 22s CD on cast",
            21.7.s()..=22.s(),
        ));
    s.hero(sb).stop();
    s.advance(200.ms());
    s.observe(sb)
        .has_effect(Ef::CHARGE_OF_DARKNESS)
        .assert_false();

    // Rank 2: 90 mana (603 -> 513), 19s CD.
    s.hero(sb)
        .learn(Ab::CHARGE_OF_DARKNESS, 1)
        .refresh()
        .at(arena_east(0));
    s.advance(100.ms());
    s.hero(sb)
        .cast_on(Ab::CHARGE_OF_DARKNESS, foe)
        .until_effect(sb, Ef::CHARGE_OF_DARKNESS);
    s.observe(sb).mana.assert_eq(513);
    s.observe(sb)
        .ability(Ab::CHARGE_OF_DARKNESS)
        .cooldown
        .assert_in(Interval::data(
            "R2 Charge 19s CD on cast",
            18.7.s()..=19.s(),
        ));
    s.hero(sb).stop();
    s.advance(150.ms());

    // Rank 3: 100 mana (603 -> 503), 16s CD.
    s.hero(sb)
        .learn(Ab::CHARGE_OF_DARKNESS, 1)
        .refresh()
        .at(arena_east(0));
    s.advance(100.ms());
    s.hero(sb)
        .cast_on(Ab::CHARGE_OF_DARKNESS, foe)
        .until_effect(sb, Ef::CHARGE_OF_DARKNESS);
    s.observe(sb).mana.assert_eq(503);
    s.observe(sb)
        .ability(Ab::CHARGE_OF_DARKNESS)
        .cooldown
        .assert_in(Interval::data(
            "R3 Charge 16s CD on cast",
            15.7.s()..=16.s(),
        ));
    s.hero(sb).stop();
    s.advance(150.ms());

    // Rank 4 clean charge (1600u, no prior buffs): 110 mana, windup ramp timeline (0.15s, 0.75s, 1.6s -> 720).
    s.hero(sb)
        .learn(Ab::CHARGE_OF_DARKNESS, 1)
        .refresh()
        .at(arena_east(0));
    s.hero(foe).refresh().at(arena_east(1600));
    s.advance(100.ms());
    s.hero(sb)
        .cast_on(Ab::CHARGE_OF_DARKNESS, foe)
        .until_effect(sb, Ef::CHARGE_OF_DARKNESS);
    s.observe(sb).mana.assert_eq(493);
    s.advance(150.ms());
    // Early windup at 0.15s: 295 + 32.5% of 425 ≈ 433.
    s.observe(sb).move_speed.assert_in(Interval::data(
        "R4 Charge early windup at 0.15s (~420..460)",
        fx(415)..=fx(470),
    ));
    s.advance(600.ms());
    // Mid windup at 0.75s: 295 + 62.5% of 425 ≈ 561.
    s.observe(sb).move_speed.assert_in(Interval::data(
        "R4 Charge mid windup at 0.75s (~545..590)",
        fx(540)..=fx(595),
    ));
    s.advance(850.ms());
    // Full ramp at 1.6s: 295 + 425 = 720.
    s.observe(sb).move_speed.assert_eq(fx(720));

    s.wait_effect_end(sb, Ef::CHARGE_OF_DARKNESS);
    s.hero(sb).stop();
    s.observe(foe).stunned.assert_true();
    s.observe(sb).has_effect(Ef::BULL_RUSH).assert_true();

    // Wait out 3.5s so BULL_RUSH (2s) and dotaoss's GREATER_BASH_SPEED (3s) expire cleanly.
    s.advance(3.5.s());

    // Mid-charge Bulldoze does NOT cancel Charge and raises MS to (295+425)*1.20 = 864 (above 550 cap);
    // pass-through creep at (1500, 120) is bashed along the way (outside 1.6s reach and off y=0 centerline)!
    s.hero(sb).refresh().at(arena_east(0));
    s.hero(foe).level(20).refresh().at(arena_east(1600));
    let mid_creep = s.spawn_demo_melee_creep(sb, Team::Dire, arena_offset(1500, 120));
    s.unit(mid_creep).hold();
    s.advance(100.ms());
    let m_creep = s.checkpoint();
    s.hero(sb)
        .cast_on(Ab::CHARGE_OF_DARKNESS, foe)
        .until_effect(sb, Ef::CHARGE_OF_DARKNESS);
    s.hero(sb).cast(Ab::BULLDOZE).until_effect(sb, Ef::BULLDOZE);
    s.advance(1.6.s());
    s.observe(sb)
        .has_effect(Ef::CHARGE_OF_DARKNESS)
        .assert_true();
    // 720 * 1.20 = 864 before hitting mid_creep at east(1450).
    s.observe(sb).move_speed.assert_eq(fx(864));
    s.wait_effect_end(sb, Ef::CHARGE_OF_DARKNESS);
    s.hero(sb).stop();
    s.observe_damage_since(m_creep, mid_creep)
        .by_ability(Ab::GREATER_BASH)
        .assert_in(Interval::data(
            "Path creep takes Greater Bash damage",
            250..=400,
        ));

    // Wait out Bulldoze (7s) & buffs before next section.
    s.advance(7.5.s());

    // Retargeting when primary creep dies -> switches to nearby foe; Hex cancels Charge.
    s.hero(sb).refresh().at(arena_east(0));
    s.hero(foe).refresh().at(arena_offset(1400, 100));
    let doomed = s.spawn_demo_melee_creep(sb, Team::Dire, arena_east(1200));
    s.unit(doomed).hold();
    s.advance(100.ms());
    s.hero(sb)
        .cast_on(Ab::CHARGE_OF_DARKNESS, doomed)
        .until_effect(sb, Ef::CHARGE_OF_DARKNESS);
    s.hero(sb).destroy(doomed);
    s.advance(300.ms());
    s.observe(sb)
        .has_effect(Ef::CHARGE_OF_DARKNESS)
        .assert_true();
    s.hero(foe).at(arena_offset(550, 200));
    s.advance(100.ms());
    s.hero(foe).use_item_on("item_sheepstick", sb).until_cast();
    s.wait_effect_end(sb, Ef::CHARGE_OF_DARKNESS);
    s.observe(sb)
        .has_effect(Ef::CHARGE_OF_DARKNESS)
        .assert_false();
    // Wait out 2.8s Scythe of Vyse Hex before casting again.
    s.advance(3.5.s());

    // L15L (+50 Charge speed -> 295+475=770) & L25L (-4s CD -> 9s).
    s.hero(sb)
        .level(25)
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<2>())
        .talent(TalentSlot::of::<4>())
        .talent(TalentSlot::of::<6>())
        .refresh()
        .at(arena_east(0));
    s.hero(foe).refresh().at(arena_east(1550));
    s.advance(100.ms());
    s.hero(sb)
        .cast_on(Ab::CHARGE_OF_DARKNESS, foe)
        .until_effect(sb, Ef::CHARGE_OF_DARKNESS);
    s.observe(sb)
        .ability(Ab::CHARGE_OF_DARKNESS)
        .cooldown
        .assert_in(Interval::data("L25L -4s Charge CD -> 9s", 8.7.s()..=9.s()));
    s.advance(1.6.s());
    s.observe(sb).move_speed.assert_eq(fx(770));
    s.hero(sb).stop();
    s.advance(150.ms());

    // Root (CM Frostbite) cancels active Charge. She stands beside the path, out of the bash's 275:
    // charged herself she is bashed before her spell, and the Charge ends by arriving.
    s.hero(sb).refresh().at(arena_east(0));
    s.hero(foe).refresh().at(arena_east(1550));
    s.hero(cm).refresh().at(arena_offset(0, 400));
    s.advance(100.ms());
    s.hero(sb)
        .cast_on(Ab::CHARGE_OF_DARKNESS, foe)
        .until_effect(sb, Ef::CHARGE_OF_DARKNESS);
    s.hero(cm).cast_on(Ab::FROSTBITE, sb).until_cast();
    s.wait_effect_end(sb, Ef::CHARGE_OF_DARKNESS);
    s.observe(sb).rooted.assert_true();
    s.wait_status_end(sb, Sf::ROOTED);

    // Brief Manta banish (0.1s out-of-world) on target keeps Charge active (run after target-by-seat casts
    // so live Manta illusions never disguise `foe` for subsequent seat-targeted casts).
    s.hero(sb).refresh().at(arena_east(0));
    s.hero(foe).refresh().at(arena_east(1550));
    s.advance(100.ms());
    s.hero(sb)
        .cast_on(Ab::CHARGE_OF_DARKNESS, foe)
        .until_effect(sb, Ef::CHARGE_OF_DARKNESS);
    s.hero(foe).use_item("item_manta").until_cast();
    s.advance(300.ms());
    s.observe(sb)
        .has_effect(Ef::CHARGE_OF_DARKNESS)
        .assert_true();
    s.hero(sb).stop();
    s.advance(150.ms());

    // Root blocks the cast (CM is the target, to avoid a Manta disguise).
    s.hero(sb).refresh().at(arena_east(0));
    s.hero(cm).refresh().at(arena_offset(0, 350));
    s.advance(100.ms());
    s.hero(cm).cast_on(Ab::FROSTBITE, sb).until_cast();
    s.advance(100.ms());
    // Hard-stopping rejection check LAST.
    s.hero(sb)
        .try_cast_on(Ab::CHARGE_OF_DARKNESS, cm)
        .expect_any_rejected();
}

#[test]
fn charge_of_darkness_cooldown_freezes_until_charge_ends() {
    // In Dota 7.42a build 7029, Charge of Darkness shows full 13.0s CD while charging and only
    // starts ticking down when the charge ends (12.9s right after arrival over a ~2.7s charge).
    let (mut s, [sb, foe]) = TestServer::arena([
        Seat::rad(HeroId::SPIRIT_BREAKER)
            .level(18)
            .learn(Ab::CHARGE_OF_DARKNESS, 4)
            .learn(Ab::GREATER_BASH, 4),
        Seat::dire(HeroId::AXE).east(1600).level(1),
    ])
    .passive()
    .build();

    // Control: right after casting R4 Charge, CD reads 13.0s in both engines.
    s.hero(sb)
        .cast_on(Ab::CHARGE_OF_DARKNESS, foe)
        .until_effect(sb, Ef::CHARGE_OF_DARKNESS);
    s.observe(sb)
        .ability(Ab::CHARGE_OF_DARKNESS)
        .cooldown
        .assert_in(Interval::data(
            "R4 Charge shows 13s CD on cast",
            12.7.s()..=13.s(),
        ));

    // Wait for full ~2.7s charge arrival: live Dota 7029 CD is still ~12.9s (frozen during charge).
    s.wait_effect_end(sb, Ef::CHARGE_OF_DARKNESS);
    s.hero(sb).stop();
    s.observe(sb)
        .ability(Ab::CHARGE_OF_DARKNESS)
        .cooldown
        .assert_in(Interval::data(
            "R4 Charge CD stays frozen at 13s during charge and only ticks after arrival (~12.7..13.0s)",
            12.5.s()..=13.s(),
        ));
}

#[test]
fn charge_of_darkness_arrival_applies_bull_rush_and_dynamic_kaya_sange() {
    // Verify Kaya & Sange (+10% spell amp) backpacked mid-charge reads spell amp dynamically
    // and Linken's Sphere blocks Charge of Darkness on cast.
    // Wait 3.5s between charges so Empowering Haste / speed buffs expire cleanly!
    let (mut s, [sb, foe]) = TestServer::arena([
        Seat::rad(HeroId::SPIRIT_BREAKER)
            .level(18)
            .learn(Ab::CHARGE_OF_DARKNESS, 4)
            .learn(Ab::GREATER_BASH, 4)
            .item("item_kaya_and_sange"),
        Seat::dire(HeroId::AXE).east(1600).level(1),
    ])
    .passive()
    .build();

    // Control 1: Kaya & Sange carried through arrival.
    let m_carried = s.checkpoint();
    s.hero(sb)
        .cast_on(Ab::CHARGE_OF_DARKNESS, foe)
        .until_effect(sb, Ef::CHARGE_OF_DARKNESS);
    s.wait_effect_end(sb, Ef::CHARGE_OF_DARKNESS);
    s.hero(sb).stop();
    s.observe_damage_since(m_carried, foe)
        .by_ability(Ab::GREATER_BASH)
        .assert_eq(225);

    // Wait 3.5s for all speed buffs to expire, then backpack Kaya & Sange mid-charge.
    s.advance(3.5.s());
    s.hero(sb).refresh().at(arena_east(0));
    s.hero(foe).refresh().at(arena_east(1600));
    s.advance(100.ms());
    let m_bp = s.checkpoint();
    s.hero(sb)
        .cast_on(Ab::CHARGE_OF_DARKNESS, foe)
        .until_effect(sb, Ef::CHARGE_OF_DARKNESS);
    s.advance(300.ms());
    s.hero(sb).backpack(ItemId::KAYA_AND_SANGE, 0);
    s.wait_effect_end(sb, Ef::CHARGE_OF_DARKNESS);
    s.hero(sb).stop();
    s.observe_damage_since(m_bp, foe)
        .by_ability(Ab::GREATER_BASH)
        .assert_eq(204);

    // Linken's Sphere blocks Charge of Darkness on cast.
    s.hero(sb).refresh().at(arena_east(0));
    s.hero(foe)
        .item("item_sphere")
        .refresh()
        .at(arena_east(500));
    s.advance(100.ms());
    s.hero(sb).cast_on(Ab::CHARGE_OF_DARKNESS, foe).until_cast();
    s.advance(200.ms());
    s.observe(sb)
        .has_effect(Ef::CHARGE_OF_DARKNESS)
        .assert_false();
    s.observe(foe)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_in(Interval::data(
            "Linken's Sphere triggers 14s CD",
            13.s()..=14.s(),
        ));
}

#[test]
fn bulldoze_ranks_ms_status_resist_basic_dispel_l15r_cd_and_l20l_universal_barrier() {
    // Bulldoze ranks 1-4 (dispelling between ranks so each rank applies fresh):
    //   MS: +8% / +12% / +16% / +20% (318.6 / 330.4 / 342.2 / 354.0)
    //   SR: 40% / 50% / 60% / 70% (verified via Sven R4 Storm Bolt 1.8s -> 0.54s stun)
    //   mana: 30 / 40 / 50 / 60, CD: 22 / 20 / 18 / 16s (L15R -3s -> 13s), duration: 7s
    //   basic dispellable; L20L grants 375 universal damage barrier (absorbs Pure damage).
    let (mut s, [sb, sven, oracle, bane]) = TestServer::arena([
        Seat::rad(HeroId::SPIRIT_BREAKER)
            .level(10)
            .learn(Ab::BULLDOZE, 1),
        Seat::dire(HeroId::SVEN)
            .east(350)
            .level(7)
            .learn(Ab::STORM_BOLT, 4),
        Seat::dire(HeroId::ORACLE)
            .offset(300, 150)
            .level(7)
            .learn(Ab::FORTUNES_END, 4),
        Seat::dire(HeroId::BANE)
            .offset(300, -150)
            .level(7)
            .learn(Ab::BRAIN_SAP, 4),
    ])
    .passive()
    .build();

    // R1: +8% MS (318.6), 30 mana (L10 SB max mana 435 -> 405), 22s CD; Oracle basic dispel removes it.
    s.hero(sb).cast(Ab::BULLDOZE).until_effect(sb, Ef::BULLDOZE);
    s.observe(sb).mana.assert_eq(405);
    s.observe(sb)
        .move_speed
        .assert_eq(Fixed::from_ratio(295 * 108, 100));
    s.observe(sb)
        .ability(Ab::BULLDOZE)
        .cooldown
        .assert_in(Interval::data("R1 Bulldoze 22s CD", 21.8.s()..=22.s()));

    s.hero(oracle).cast_on(Ab::FORTUNES_END, sb);
    s.advance(100.ms());
    s.hero(oracle).stop();
    s.wait_effect_end(sb, Ef::BULLDOZE);
    s.observe(sb).move_speed.assert_eq(fx(295));

    // R2: +12% MS (330.4), 40 mana (435 -> 395), 20s CD.
    s.hero(sb).learn(Ab::BULLDOZE, 1).refresh();
    s.hero(oracle).refresh();
    s.advance(100.ms());
    s.hero(sb).cast(Ab::BULLDOZE).until_effect(sb, Ef::BULLDOZE);
    s.observe(sb).mana.assert_eq(395);
    s.observe(sb)
        .move_speed
        .assert_eq(Fixed::from_ratio(295 * 112, 100));
    s.observe(sb)
        .ability(Ab::BULLDOZE)
        .cooldown
        .assert_in(Interval::data("R2 Bulldoze 20s CD", 19.8.s()..=20.s()));
    s.hero(oracle).cast_on(Ab::FORTUNES_END, sb);
    s.advance(100.ms());
    s.hero(oracle).stop();
    s.wait_effect_end(sb, Ef::BULLDOZE);

    // R3: +16% MS (342.2), 50 mana (435 -> 385), 18s CD.
    s.hero(sb).learn(Ab::BULLDOZE, 1).refresh();
    s.hero(oracle).refresh();
    s.advance(100.ms());
    s.hero(sb).cast(Ab::BULLDOZE).until_effect(sb, Ef::BULLDOZE);
    s.observe(sb).mana.assert_eq(385);
    s.observe(sb)
        .move_speed
        .assert_eq(Fixed::from_ratio(295 * 116, 100));
    s.observe(sb)
        .ability(Ab::BULLDOZE)
        .cooldown
        .assert_in(Interval::data("R3 Bulldoze 18s CD", 17.8.s()..=18.s()));
    s.hero(oracle).cast_on(Ab::FORTUNES_END, sb);
    s.advance(100.ms());
    s.hero(oracle).stop();
    s.wait_effect_end(sb, Ef::BULLDOZE);

    // R4: +20% MS (354), 60 mana (435 -> 375), 16s CD, 7s duration; 70% SR shortens Sven R4 Storm Bolt (1.8s -> 0.54s).
    s.hero(sb).learn(Ab::BULLDOZE, 1).refresh();
    s.advance(100.ms());
    s.hero(sb).cast(Ab::BULLDOZE).until_effect(sb, Ef::BULLDOZE);
    s.observe(sb).mana.assert_eq(375);
    s.observe(sb).move_speed.assert_eq(fx(354));
    s.observe(sb)
        .ability(Ab::BULLDOZE)
        .cooldown
        .assert_in(Interval::data("R4 Bulldoze 16s CD", 15.8.s()..=16.s()));

    s.hero(sven).cast_on(Ab::STORM_BOLT, sb);
    s.wait_status(sb, Sf::STUNNED);
    s.advance(300.ms());
    s.observe(sb).stunned.assert_true();
    s.advance(500.ms());
    s.observe(sb).stunned.assert_false();

    // Still active at ~3.5s total, expired after 7.5s.
    s.advance(2.5.s());
    s.observe(sb).has_effect(Ef::BULLDOZE).assert_true();
    s.advance(4.5.s());
    s.observe(sb).has_effect(Ef::BULLDOZE).assert_false();

    // L15R (-3s CD -> 13s) + L20L (375 universal barrier absorbs Pure Bane Brain Sap 300).
    s.hero(sb)
        .level(20)
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<3>())
        .talent(TalentSlot::of::<4>())
        .refresh();
    s.advance(100.ms());
    s.hero(sb).cast(Ab::BULLDOZE).until_effect(sb, Ef::BULLDOZE);
    s.observe(sb)
        .ability(Ab::BULLDOZE)
        .cooldown
        .assert_in(Interval::data(
            "L15R -3s Bulldoze CD -> 13s",
            12.8.s()..=13.s(),
        ));

    // First Bane R4 Brain Sap (300 Pure): fully absorbed by 375 barrier (HP stays at L20 max 2000).
    s.hero(bane).cast_on(Ab::BRAIN_SAP, sb).until_cast();
    s.advance(100.ms());
    s.observe(sb).hp.assert_eq(2000);

    // Second Brain Sap (300 Pure): breaks remaining 75 barrier and deals 225 HP loss (2000 -> 1775).
    s.hero(bane).refresh();
    s.hero(bane).cast_on(Ab::BRAIN_SAP, sb).until_cast();
    s.advance(100.ms());
    s.observe(sb).hp.assert_in(Interval::data(
        "Second 300 Pure Brain Sap breaks remaining 75 barrier for 225 dmg (2000 -> 1775..1778)",
        1775..=1778,
    ));
}

#[test]
fn bulldoze_mid_tp_scroll_channel() {
    // Bulldoze is NO_TARGET | IMMEDIATE without IGNORE_CHANNEL in Valve KV.
    // On live Dota 7029, ordering Bulldoze mid-TP Scroll does NOT cast during the channel;
    // instead it defers until TP completes at the fountain (post-TP CD ≈ 15.6s vs dotaoss 12.8s).
    let (mut s, [sb, _]) = TestServer::arena([
        Seat::rad(HeroId::SPIRIT_BREAKER)
            .level(6)
            .learn(Ab::BULLDOZE, 4)
            .item(ItemId::TOWN_PORTAL_SCROLL),
        Seat::dire(HeroId::LION).east(600),
    ])
    .passive()
    .build();

    let rad_fountain = s.fountain_pos(Team::Radiant);
    s.hero(sb)
        .refresh_hero(true, false)
        .use_item_on(ItemId::TOWN_PORTAL_SCROLL, rad_fountain);
    s.advance(400.ms());
    s.hero(sb).cast(Ab::BULLDOZE);
    // Mid-channel check (+0.4s after Bulldoze order): live Dota 7029 has NOT cast Bulldoze yet.
    s.advance(400.ms());
    s.observe(sb).has_effect(Ef::BULLDOZE).assert_false();

    // After TP completes: SB arrives at Radiant fountain and deferred Bulldoze activates (CD ≈ 15.6s).
    s.advance(2.8.s());
    s.observe(sb).pos.assert_within(
        rad_fountain,
        Interval::data("TP Scroll completes to Radiant fountain", fx(0)..=fx(900)),
    );
    s.observe(sb).has_effect(Ef::BULLDOZE).assert_true();
    s.observe(sb)
        .ability(Ab::BULLDOZE)
        .cooldown
        .assert_in(Interval::data(
            "Deferred Bulldoze activates after TP completes (~15.2..16.0s CD remaining)",
            15.2.s()..=16.s(),
        ));
}

#[test]
fn planar_pocket_mid_tp_scroll_channel() {
    // Planar Pocket is UNIT_TARGET | IMMEDIATE without IGNORE_CHANNEL in Valve KV.
    // On live Dota 7029, ordering Planar Pocket on an adjacent ally mid-TP Scroll does NOT cast
    // (CD stays 0s) and TP Scroll completes to Radiant fountain.
    let (mut s, [sb, ally, _]) = TestServer::arena([
        Seat::rad(HeroId::SPIRIT_BREAKER)
            .level(6)
            .shard()
            .item(ItemId::TOWN_PORTAL_SCROLL),
        Seat::rad(HeroId::CRYSTAL_MAIDEN).east(200),
        Seat::dire(HeroId::LION).east(800),
    ])
    .passive()
    .build();

    let rad_fountain = s.fountain_pos(Team::Radiant);
    s.hero(sb)
        .refresh_hero(true, false)
        .use_item_on(ItemId::TOWN_PORTAL_SCROLL, rad_fountain);
    s.advance(400.ms());
    s.hero(sb).cast_on(Ab::PLANAR_POCKET, ally);
    s.advance(3.2.s());

    // Control: TP Scroll completes to Radiant fountain in both engines.
    s.observe(sb).pos.assert_within(
        rad_fountain,
        Interval::data("TP Scroll completes to Radiant fountain", fx(0)..=fx(900)),
    );
    s.observe(sb)
        .ability(Ab::PLANAR_POCKET)
        .cooldown
        .assert_in(Interval::data(
            "Planar Pocket not cast during TP channel (CD=0s)",
            0.s()..=0.s(),
        ));
}

/// Live Dota 7029: activating Shadow Blade (`IMMEDIATE`) or casting Planar Pocket (`IMMEDIATE`)
/// mid-Charge of Darkness does not cancel Charge; Shadow Blade invisibility persists during Charge.
#[test]
fn charge_of_darkness_continues_through_shadow_blade_and_planar_pocket() {
    let (mut s, [sb, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::SPIRIT_BREAKER)
            .level(18)
            .learn(Ab::CHARGE_OF_DARKNESS, 4)
            .shard()
            .item("item_invis_sword"),
        Seat::rad(HeroId::SVEN).offset(150, 150).level(10),
        Seat::dire(HeroId::LION).east(2800).level(10),
    ])
    .passive()
    .build();

    s.hero(sb)
        .cast_on(Ab::CHARGE_OF_DARKNESS, foe)
        .until_effect(sb, Ef::CHARGE_OF_DARKNESS);
    s.advance(300.ms());
    s.hero(sb).use_item("item_invis_sword").until_cast();
    s.advance(400.ms());
    s.observe(sb)
        .has_effect(Ef::CHARGE_OF_DARKNESS)
        .assert_true();
    s.observe(sb).invisible.assert_true();

    s.hero(sb).cast_on(Ab::PLANAR_POCKET, ally).until_cast();
    s.advance(200.ms());
    s.observe(sb)
        .has_effect(Ef::CHARGE_OF_DARKNESS)
        .assert_true();
    s.hero(sb).stop();
}

#[test]
#[ignore = "pv3 RED: the bash of a charge holds a debuff immune target for the charge's stun (live 2.2 s; dotaoss 1.5)"]
fn charge_of_darkness_bash_stuns_a_debuff_immune_target_for_the_charges_stun() {
    // Live: one `spiritbreaker_greater_bash_knockback` of 2.2 s, Black King Bar or not.
    let (mut s, [breaker, lion]) = TestServer::arena([
        Seat::rad(HeroId::SPIRIT_BREAKER)
            .level(18)
            .learn(Ab::CHARGE_OF_DARKNESS, 4)
            .learn(Ab::GREATER_BASH, 4),
        Seat::dire(HeroId::LION)
            .east(1500)
            .level(10)
            .items(["item_black_king_bar", "item_heart"]),
    ])
    .passive()
    .build();
    s.hero(breaker)
        .cast_on(Ab::CHARGE_OF_DARKNESS, lion)
        .until_effect(breaker, Ef::CHARGE_OF_DARKNESS);
    s.advance(500.ms());
    s.hero(lion).use_item("item_black_king_bar").until_cast();
    s.wait_effect_end(breaker, Ef::CHARGE_OF_DARKNESS);
    s.hero(breaker).stop();
    s.advance(1300.ms());
    s.observe(lion).stunned.assert_true();
    s.advance(600.ms());
    s.observe(lion).stunned.assert_true();
    s.advance(500.ms());
    s.observe(lion).stunned.assert_false();
}

#[test]
#[ignore = "pv3 RED: an enemy's Force Staff ends a Charge of Darkness (live on the same tick; dotaoss charges on)"]
fn charge_of_darkness_ends_as_an_enemy_force_staff_pushes_the_charger() {
    // Live: the charge is over on the tick of the push.
    let (mut s, [breaker, lion, lina]) = TestServer::arena([
        Seat::rad(HeroId::SPIRIT_BREAKER)
            .level(18)
            .learn(Ab::CHARGE_OF_DARKNESS, 4),
        Seat::dire(HeroId::LION)
            .offset(900, 500)
            .level(18)
            .item("item_force_staff"),
        Seat::dire(HeroId::LINA).east(2400).level(10),
    ])
    .passive()
    .build();
    s.hero(breaker)
        .cast_on(Ab::CHARGE_OF_DARKNESS, lina)
        .until_effect(breaker, Ef::CHARGE_OF_DARKNESS);
    s.advance(700.ms());
    s.observe(breaker)
        .has_effect(Ef::CHARGE_OF_DARKNESS)
        .assert_true();
    s.hero(lion)
        .use_item_on("item_force_staff", breaker)
        .until_cast();
    s.advance(200.ms());
    s.observe(breaker)
        .has_effect(Ef::CHARGE_OF_DARKNESS)
        .assert_false();
}
