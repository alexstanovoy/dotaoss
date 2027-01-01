//! Katana abilities: Echo Slash (Q), Grappling Claw (W), Kazurai Katana (E), Raptor Dance (R) (build 7029).

use dotaoss_proto::{AbilityId as Ab, DamageKind, EffectId as Ef, Fixed, HeroId, ItemId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, TestServer, arena_east, arena_offset, item,
};

use super::fx;

#[test]
fn echo_slash_ranks_mana_cd_step_l25l_3_strikes_gleipnir_kaya_and_bkb() {
    // Build 7029: mana 75/90/105/120, CD 21/18/15/12s, cast point 0.2s, travel_distance 250,
    // katana_distance 800, katana_radius 200 (+75 Gleipnir -> 275),
    // katana_echo_damage 30/45/60/75%, echo_base_damage 40/70/100/130 (Physical, no Kaya spell amp, pierces BKB!),
    // 2 strikes at 1.2s interval -> L25L (+1 strike = 3, -0.6s interval = 0.6s!).
    let (mut s, [kez, foe, edge_foe, bkb_foe]) = TestServer::arena([
        Seat::rad(HeroId::KEZ)
            .level(25)
            .skills(&[(Ab::KAZURAI_KATANA, 4)])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(500)
            .level(1)
            .items([ItemId::HEART; 2])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .at(arena_offset(500, 260)) // outside bare 200+24=224u, inside Gleipnir 275+24=299u!
            .level(1)
            .items([ItemId::HEART])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .at(arena_offset(650, 0))
            .level(1)
            .items([ItemId::HEART, item("item_black_king_bar")])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Face east permanently via move_to + hold!
    s.hero(kez).move_to(arena_east(50));
    s.advance(200.ms());
    s.hero(kez).at(ARENA_WEST).hold();

    // 1. Rank 1: 75 mana, 21s CD, steps 250u east, hits foe twice (0s & 1.2s), misses edge_foe (260u)!
    s.hero(kez).learn(Ab::ECHO_SLASH, 1);
    s.set_mana(kez, 300);
    let m1 = s.checkpoint();
    s.hero(kez).cast(Ab::ECHO_SLASH).until_cast();
    s.observe(kez)
        .mana
        .assert_in(Interval::data("Echo Slash R1 75 mana", 224..=228));
    s.observe(kez)
        .ability(Ab::ECHO_SLASH)
        .cooldown
        .assert_in(Interval::data("Echo Slash R1 21s CD", 20.5.s()..=21.s()));
    s.advance(100.ms()); // after strike 1 & 250u step (before strike 2 at 1.2s)
    s.observe(kez).pos.assert_within(
        arena_east(250),
        Interval::data("Echo Slash 250u step", fx(0)..=fx(25)),
    );
    s.observe_damage_since(m1, foe)
        .by(Ab::ECHO_SLASH)
        .assert_in(Interval::data("Echo Slash R1 strike 1 dmg", 60..=95));
    s.advance(1.5.s()); // after strike 2 at 1.2s
    s.observe_damage_since(m1, foe)
        .by(Ab::ECHO_SLASH)
        .assert_in(Interval::data(
            "Echo Slash R1 2 strikes total dmg",
            120..=190,
        ));
    s.observe_damage_since(m1, edge_foe).total().assert_eq(0);

    // 2. Rank 4 + Kaya (no spell amp on physical instant attack) + Gleipnir (hits edge_foe at 260u) + L25L (3 strikes at 0.6s)!
    s.hero(kez)
        .at(ARENA_WEST)
        .hold()
        .learn(Ab::ECHO_SLASH, 3)
        .item(ItemId::KAYA)
        .item("item_gungir")
        .talent("special_bonus_unique_kez_echo_slash_strike_count")
        .refresh_hero(true, true);
    s.hero(foe).set_pools(100, 100);
    s.hero(edge_foe).set_pools(100, 100);
    s.hero(bkb_foe).set_pools(100, 100);
    s.hero(bkb_foe).use_item("item_black_king_bar").until_cast();
    s.set_mana(kez, 300);
    let m4 = s.checkpoint();
    s.hero(kez).cast(Ab::ECHO_SLASH).until_cast();
    s.observe(kez)
        .mana
        .assert_in(Interval::data("Echo Slash R4 120 mana", 179..=183));
    s.observe(kez)
        .ability(Ab::ECHO_SLASH)
        .cooldown
        .assert_in(Interval::data("Echo Slash R4 12s CD", 11.5.s()..=12.s()));
    // Timeline with L25L (3 strikes at t=0.0, 0.6, 1.2s): check at 0.15s (1), 0.90s (2), 1.65s (3)!
    s.advance(150.ms());
    s.observe_damage_since(m4, foe)
        .by(Ab::ECHO_SLASH)
        .assert_in(Interval::data("Echo Slash R4 strike 1", 175..=255));
    s.advance(750.ms()); // t=0.90s (2 strikes landed!)
    s.observe_damage_since(m4, foe)
        .by(Ab::ECHO_SLASH)
        .assert_in(Interval::data(
            "Echo Slash R4+L25L 2 strikes at 0.90s",
            350..=510,
        ));
    s.advance(750.ms()); // t=1.65s (all 3 strikes landed!)
    s.observe_damage_since(m4, foe)
        .by(Ab::ECHO_SLASH)
        .assert_in(Interval::data(
            "Echo Slash R4+L25L 3 strikes at 1.65s",
            525..=765,
        ));
    // Gleipnir widened katana_radius 200 -> 275 hits edge_foe at y=260; pierces BKB!
    s.observe_damage_since(m4, edge_foe)
        .by(Ab::ECHO_SLASH)
        .assert_in(Interval::data(
            "Gleipnir Echo Slash hits 260u edge_foe",
            525..=765,
        ));
    s.observe_damage_since(m4, bkb_foe)
        .by(Ab::ECHO_SLASH)
        .assert_in(Interval::data("Echo Slash pierces BKB", 525..=765));
}

#[test]
fn grappling_claw_ranks_range_mana_cd_pull_bkb_disarm_root_and_linkens() {
    // Build 7029: mana 40, CD 13/11/9/7s, cast range 650/750/850/950,
    // projectile_speed 3000, grapple_speed 1800, slow 70/80/90/100% for 0.7/0.8/0.9/1.0s,
    // ROOT_DISABLES, targets BKB (pulls Kez, slow suppressed), disarmed pulls & slows with 0 attack dmg,
    // Linken's blocks pull!
    let (mut s, [kez, foe, far_foe]) = TestServer::arena([
        Seat::rad(HeroId::KEZ).level(18).held().no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(450)
            .level(1)
            .items([
                ItemId::HEART,
                ItemId::HEART,
                item("item_black_king_bar"),
                ItemId::LINKENS_SPHERE,
            ])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(850) // out of R1 650u range, inside R4 950u range!
            .level(1)
            .items([ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. R1 (40 mana, 13s CD, 650u range): blocked by Linken's on foe!
    s.hero(kez).learn(Ab::GRAPPLING_CLAW, 1);
    s.set_mana(kez, 200);
    s.hero(kez).cast_on(Ab::GRAPPLING_CLAW, foe).until_cast();
    s.hero(kez).hold(); // prevent post-cast walk after Linken's pop
    s.observe(kez)
        .mana
        .assert_in(Interval::data("Grappling Claw 40 mana", 159..=163));
    s.observe(kez)
        .ability(Ab::GRAPPLING_CLAW)
        .cooldown
        .assert_in(Interval::data(
            "Grappling Claw R1 13s CD",
            12.5.s()..=13.s(),
        ));
    s.advance(400.ms());
    // Linken's popped -> Kez did NOT pull across the arena!
    s.observe(kez).pos.assert_within(
        ARENA_WEST,
        Interval::data("Linken's blocks Grappling Claw pull", fx(0)..=fx(30)),
    );

    // 2. R4 (7s CD, 950u range): waits for 3000 u/s hook before pulling to far_foe at 850u,
    //    applies 100% slow (MS = 100 floor) for 1.0s & lands attack!
    s.hero(kez)
        .learn(Ab::GRAPPLING_CLAW, 3)
        .refresh_hero(true, true);
    let m_far = s.checkpoint();
    s.hero(kez)
        .cast_on(Ab::GRAPPLING_CLAW, far_foe)
        .until_cast();
    s.observe(kez)
        .ability(Ab::GRAPPLING_CLAW)
        .cooldown
        .assert_in(Interval::data("Grappling Claw R4 7s CD", 6.5.s()..=7.s()));
    // Immediately after cast: hook in flight at 3000 u/s (~283ms to reach 850u) -> Kez still at ARENA_WEST!
    s.observe(kez).pos.assert_within(
        ARENA_WEST,
        Interval::data("Kez waits for 3000 u/s hook impact", fx(0)..=fx(20)),
    );
    s.advance(900.ms()); // hook landed & pulled to far_foe!
    s.observe(kez).pos.assert_within(
        arena_east(850),
        Interval::data("Grappling Claw pulls to far_foe", fx(0)..=fx(160)),
    );
    s.observe(far_foe).move_speed.assert_eq(fx(100));
    s.observe_damage_since(m_far, far_foe)
        .total()
        .assert_in(Interval::data(
            "Grappling Claw landing attack damage",
            70..=150,
        ));

    // 3. BKB enemy: pulls Kez while slow is suppressed!
    s.hero(kez).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.hero(kez).cast_on(Ab::GRAPPLING_CLAW, foe).until_cast();
    s.advance(800.ms());
    s.observe(kez).pos.assert_within(
        arena_east(450),
        Interval::data("Grappling Claw pulls to BKB foe", fx(0)..=fx(160)),
    );
    s.observe(foe).move_speed.assert_eq(fx(290)); // slow suppressed under BKB

    // 4. Rooted Kez cannot cast Grappling Claw (ROOT_DISABLES)!
    s.hero(kez).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.hero(kez).root_self(2.s());
    s.hero(kez)
        .try_cast_on(Ab::GRAPPLING_CLAW, far_foe)
        .expect_any_rejected();
    s.advance(2.2.s());

    // 5. Disarmed Kez still pulls and slows with Grappling Claw, without landing the attack!
    s.hero(kez).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.hero(kez).disarm_self(2.s());
    let m_dis = s.checkpoint();
    s.hero(kez)
        .cast_on(Ab::GRAPPLING_CLAW, far_foe)
        .until_cast();
    s.advance(900.ms());
    s.observe(far_foe).move_speed.assert_eq(fx(100));
    s.observe_damage_since(m_dis, far_foe).total().assert_eq(0);
}

#[test]
fn kazurai_katana_dispel_active_mana_cd_shard_backstab_stun_and_disarm_block() {
    // Build 7029: Basic Dispel (Lotus Orb) cleanses Kazurai Katana bleed (0 ticks after dispel),
    // active impale costs 40 mana / 6s CD at R4, blocked by Disarm,
    // without Shard does NOT stun & 0 lifesteal, with Shard from behind STUNS!
    let (mut s, [kez, foe]) = TestServer::arena([
        Seat::rad(HeroId::KEZ)
            .level(20)
            .skills(&[(Ab::KAZURAI_KATANA, 4)])
            .items([ItemId::RAPIER])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(120)
            .level(20)
            .items([
                ItemId::HEART,
                ItemId::HEART,
                ItemId::HEART,
                ItemId::LOTUS_ORB,
            ])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. Apply bleed -> Basic Dispel (Lotus Orb) cleanses bleed -> 0 ticks over 1.5s!
    for _ in 0..2 {
        s.hero(kez).attack(foe).until_hit_on(foe);
        s.hero(kez).hold();
    }
    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();
    let m_after_dispel = s.checkpoint();
    s.advance(1.5.s());
    s.observe_damage_since(m_after_dispel, foe)
        .by(Ab::KAZURAI_KATANA)
        .assert_eq(0);
    s.advance(5.s()); // wait Lotus Orb off

    // 2. Active impale without Shard: 40 mana, 6s CD, NOT stunned, 0 lifesteal!
    for _ in 0..2 {
        s.hero(kez).attack(foe).until_hit_on(foe);
        s.hero(kez).hold();
    }
    s.set_mana(kez, 200);
    s.set_hp(kez, 400);
    let hp_no_shard = s.observe(kez).hp;
    s.hero(kez).cast_on(Ab::KAZURAI_KATANA, foe).until_cast();
    s.advance(100.ms());
    s.observe(kez)
        .mana
        .assert_in(Interval::data("Kazurai Katana active 40 mana", 159..=165));
    s.observe(kez)
        .ability(Ab::KAZURAI_KATANA)
        .cooldown
        .assert_in(Interval::data("Kazurai Katana R4 6s CD", 5.4.s()..=6.s()));
    s.observe(foe).stunned.assert_false();
    s.advance(600.ms()); // after 0.5s impale completes -> still 0 lifesteal without Shard!
    (s.observe(kez).hp - hp_no_shard).assert_in(Interval::data(
        "Kazurai impale without Shard: 0 lifesteal",
        0..=25,
    ));

    // 3. With Shard + foe facing EAST (Kez is BEHIND foe!): backstab STUNS 0.5s AND heals after impale!
    s.hero(foe).move_to(arena_east(220));
    s.advance(300.ms());
    s.hero(foe).at(arena_east(120)).hold(); // permanently facing east!
    s.hero(kez).shard().refresh_hero(true, true);
    s.hero(foe).set_pools(100, 100);
    for _ in 0..3 {
        s.hero(kez).attack(foe).until_hit_on(foe);
        s.hero(kez).hold();
    }
    s.set_hp(kez, 400);
    let hp_shard = s.observe(kez).hp;
    s.hero(kez).cast_on(Ab::KAZURAI_KATANA, foe).until_cast();
    s.advance(100.ms());
    s.observe(foe).stunned.assert_true();
    s.advance(650.ms()); // past 0.5s impale end -> bleed burst + Shard 100% lifesteal landed in both engines!
    s.observe(foe).stunned.assert_false();
    (s.observe(kez).hp - hp_shard).assert_in(Interval::data(
        "Kazurai Shard impale 100% lifesteal after impale",
        90..=1600,
    ));
}

#[test]
fn kazurai_katana_bleed_deals_pct_per_second_not_divided_by_7() {
    // Live Dota 7029: katana_bleed_attack_damage_pct (12% R4 + 3.5% L20R = 15.5%) deals ~15.5% of
    // attack damage PER SECOND (214 damage over 2.2s after 3 Rapier attacks on L20 Lion; control:
    // Basic Dispel via Lotus Orb stops bleed to 0 damage over 1.5s).
    let (mut s, [kez, foe]) = TestServer::arena([
        Seat::rad(HeroId::KEZ)
            .level(20)
            .skills(&[(Ab::KAZURAI_KATANA, 4)])
            .items([ItemId::RAPIER])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(120)
            .level(20)
            .items([
                ItemId::HEART,
                ItemId::HEART,
                ItemId::HEART,
                ItemId::LOTUS_ORB,
            ])
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(kez)
        .talent("special_bonus_unique_kez_kazura_katana_bleed_damage");
    for _ in 0..3 {
        s.hero(kez).attack(foe).until_hit_on(foe);
        s.hero(kez).hold();
    }

    // 2 bleed ticks over 2.2s deal ~214 dmg on live Dota 7029!
    let m_bleed = s.checkpoint();
    s.advance(2.2.s());
    s.observe_damage_since(m_bleed, foe)
        .by(Ab::KAZURAI_KATANA)
        .assert_in(Interval::data(
            "Kazurai Katana R4+L20R 2 bleed ticks (~214)",
            160..=270,
        ));

    // Control: Basic Dispel (Lotus Orb) cleanses bleed -> 0 damage over 1.5s in BOTH engines!
    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();
    let m_after = s.checkpoint();
    s.advance(1.5.s());
    s.observe_damage_since(m_after, foe)
        .by(Ab::KAZURAI_KATANA)
        .assert_eq(0);
}

#[test]
fn kazurai_katana_active_impale_delays_burst_heal_to_end_and_does_not_root() {
    // Live Dota 7029:
    //   1. Non-Shard impale holds the target (MS=1) WITHOUT setting IsRooted() (rooted == false).
    //   2. Shard impale delays bleed burst & 100% lifesteal until the END of the 0.5s impale
    //      (at t=100ms hp_delta == ~9 [no heal yet!]; at t=750ms hp_delta >= 150 [burst healed!]).
    let (mut s, [kez, foe]) = TestServer::arena([
        Seat::rad(HeroId::KEZ)
            .level(20)
            .skills(&[(Ab::KAZURAI_KATANA, 4)])
            .items([ItemId::RAPIER])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(120)
            .level(20)
            .items([ItemId::HEART; 3])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1: Non-Shard impale sets rooted == false on live Dota!
    for _ in 0..2 {
        s.hero(kez).attack(foe).until_hit_on(foe);
        s.hero(kez).hold();
    }
    s.hero(kez).cast_on(Ab::KAZURAI_KATANA, foe).until_cast();
    s.advance(100.ms());
    s.observe(foe).rooted.assert_false();
    s.observe(foe).stunned.assert_false();
    s.advance(600.ms());

    // 2 + Control: Shard impale does NOT heal at t=100ms, DOES heal after 0.5s impale ends!
    s.hero(kez).shard().refresh_hero(true, true);
    s.hero(foe).set_pools(100, 100);
    for _ in 0..3 {
        s.hero(kez).attack(foe).until_hit_on(foe);
        s.hero(kez).hold();
    }
    s.set_hp(kez, 300);
    let hp0 = s.observe(kez).hp;
    s.hero(kez).cast_on(Ab::KAZURAI_KATANA, foe).until_cast();
    s.advance(100.ms());
    // At t=100ms (mid 0.5s impale): NO burst heal yet on live Dota (~9 regen only)!
    (s.observe(kez).hp - hp0.clone()).assert_in(Interval::data(
        "Shard impale has not burst-healed yet at 100ms",
        0..=25,
    ));
    s.advance(650.ms()); // past 0.5s impale end -> control: Shard burst heal HAS landed!
    // Live Dota 7029 heals ~1000 by then (burst + 100% lifesteal).
    (s.observe(kez).hp - hp0).assert_in(Interval::data(
        "Shard impale burst + 100% lifesteal after 0.5s: ~1000, moved under 10 by the 3 Rapier attack rolls (live 997, 998, 1001 in three sessions)",
        990..=1010,
    ));
}

#[test]
fn kazurai_katana_passive_bleed_disabled_by_break() {
    // Live Dota 7029: Break stops Kez's attacks from applying Kazurai Katana passive bleed (0 bleed dmg
    // over 2.2s while Broken; control: unbroken attack deals bleed damage over 2.2s in both engines).
    let (mut s, [kez, foe]) = TestServer::arena([
        Seat::rad(HeroId::KEZ)
            .level(18)
            .skills(&[(Ab::KAZURAI_KATANA, 4)])
            .items([ItemId::RAPIER])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(120)
            .level(10)
            .items([ItemId::HEART; 3])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Control: unbroken attack deals bleed damage over 2.2s!
    s.hero(kez).attack(foe).until_hit_on(foe);
    s.hero(kez).hold();
    let m_ctrl = s.checkpoint();
    s.advance(2.2.s());
    s.observe_damage_since(m_ctrl, foe)
        .by(Ab::KAZURAI_KATANA)
        .assert_in(Interval::data(
            "Control: unbroken Kazurai bleed ticks",
            2..=250,
        ));
    s.advance(6.s()); // wait 7s bleed fully expired

    // Probe: Broken Kez attacks -> 0 bleed damage over 2.2s!
    s.hero(kez).break_passives(3.s());
    s.advance(100.ms());
    s.hero(kez).attack(foe).until_hit_on(foe);
    s.hero(kez).hold();
    let m_brk = s.checkpoint();
    s.advance(2.2.s());
    s.observe_damage_since(m_brk, foe)
        .by(Ab::KAZURAI_KATANA)
        .assert_eq(0);
}

#[test]
fn raptor_dance_ranks_windup_invuln_dispel_l10l_l15l_gleipnir_bkb_lifesteal_and_stun_cancel() {
    // Build 7029: mana 100/125/150, CD 40/35/30s, cast point 1.0s (does NOT stun or spend mana early),
    // windup starts with Basic Dispel + 0.2s invuln; stun after 0.2s cancels before slashes;
    // during slashes: silenced+muted+disarmed, NOT debuff_immune;
    // 4 strikes (+1 L15L = 5) at 0.25s interval, radius 425 (+50 L10L = 475, +75 Gleipnir = 550),
    // Physical 50/100/150 + 2.75/3.25/3.75% max HP, pierces BKB, 100% hero lifesteal!
    let (mut s, [kez, cm, foe, edge_foe]) = TestServer::arena([
        Seat::rad(HeroId::KEZ).level(18).held().no_auto_attack(),
        Seat::dire(HeroId::CRYSTAL_MAIDEN)
            .at(arena_offset(0, 620)) // outside 550u even with L10L+Gleipnir
            .level(7)
            .skills(&[(Ab::CRYSTAL_NOVA, 4)])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(250)
            .level(1)
            .items([ItemId::HEART, ItemId::HEART, item("item_black_king_bar")])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(520) // outside bare 425+24=449u & L10L 475+24=499u, inside L10L+Gleipnir 550+24=574u!
            .level(1)
            .items([ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. R1: 100 mana, 40s CD, windup Basic Dispel + 0.2s invuln, does NOT spend mana/stun at 0.4s,
    //    hits BKB foe (pierces immunity), misses edge_foe (520u), heals 100% of damage dealt!
    s.hero(kez).learn(Ab::RAPTOR_DANCE, 1);
    s.hero(cm)
        .cast_on(Ab::CRYSTAL_NOVA, ARENA_WEST)
        .until_effect(kez, Ef::CRYSTAL_NOVA);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.set_mana(kez, 300);
    s.set_hp(kez, 400);
    let hp_r1 = s.observe(kez).hp;
    let m1 = s.checkpoint();
    s.hero(kez).cast(Ab::RAPTOR_DANCE);
    s.advance(70.ms());
    s.observe(kez).has_effect(Ef::CRYSTAL_NOVA).assert_false();
    s.observe(kez).invulnerable.assert_true();
    s.advance(330.ms()); // t=0.4s (past 0.2s invuln, mid 1.0s cast point)
    s.observe(kez).invulnerable.assert_false();
    s.observe(kez).stunned.assert_false();
    s.observe(kez).mana.assert_in(Interval::data(
        "Raptor Dance preserves mana during windup",
        298..=305,
    ));
    s.advance(800.ms()); // t=1.2s (inside slashes!)
    s.observe(kez)
        .mana
        .assert_in(Interval::data("Raptor Dance R1 100 mana", 198..=208));
    s.observe(kez)
        .ability(Ab::RAPTOR_DANCE)
        .cooldown
        .assert_in(Interval::data("Raptor Dance R1 40s CD", 39.s()..=40.s()));
    s.observe(kez).debuff_immune.assert_false();
    s.observe(kez).silenced.assert_true();
    s.observe(kez).muted.assert_true();
    s.observe(kez).disarmed.assert_true();
    s.advance(1.2.s()); // wait all 4 strikes finish!
    s.observe(kez).has_effect(Ef::RAPTOR_DANCE).assert_false();
    s.observe_damage_since(m1, foe)
        .by(Ab::RAPTOR_DANCE)
        .assert_in(Interval::data(
            "Raptor Dance R1 4 strikes through BKB",
            320..=440,
        ));
    s.observe_damage_since(m1, edge_foe).total().assert_eq(0);
    (s.observe(kez).hp - hp_r1).assert_in(Interval::data(
        "Raptor Dance R1 100% hero lifesteal",
        320..=460,
    ));

    // 2. R3 + L10L (+50 radius) + L15L (+1 strike = 5) + Gleipnir (+75 -> 550u hits edge_foe at 520u)!
    s.hero(kez)
        .learn(Ab::RAPTOR_DANCE, 2)
        .talent("special_bonus_unique_kez_raptor_dance_radius")
        .talent("special_bonus_unique_kez_raptor_dance_strikes")
        .item("item_gungir")
        .refresh_hero(true, true);
    s.hero(foe).set_pools(100, 100);
    s.hero(edge_foe).set_pools(100, 100);
    s.set_mana(kez, 300);
    let m3 = s.checkpoint();
    s.hero(kez).cast(Ab::RAPTOR_DANCE);
    s.advance(2.5.s());
    s.observe(kez)
        .mana
        .assert_in(Interval::data("Raptor Dance R3 150 mana", 148..=165));
    s.observe(kez)
        .ability(Ab::RAPTOR_DANCE)
        .cooldown
        .assert_in(Interval::data("Raptor Dance R3 30s CD", 27.5.s()..=29.s()));
    s.observe_damage_since(m3, foe)
        .by(Ab::RAPTOR_DANCE)
        .assert_in(Interval::data(
            "Raptor Dance R3+L15L 5 strikes total",
            850..=1120,
        ));
    s.observe_damage_since(m3, edge_foe)
        .by(Ab::RAPTOR_DANCE)
        .assert_in(Interval::data(
            "Raptor Dance L10L+Gleipnir hits 520u edge_foe",
            650..=920,
        ));

    // 3. Stun after 0.2s invuln cancels Raptor Dance before any strike lands!
    s.hero(kez).refresh_hero(true, true);
    s.hero(foe)
        .learn(Ab::EARTH_SPIKE, 4)
        .refresh_hero(true, true);
    let m_cancel = s.checkpoint();
    s.hero(kez).cast(Ab::RAPTOR_DANCE);
    s.advance(250.ms()); // past 0.2s invuln
    s.hero(foe).cast_on(Ab::EARTH_SPIKE, kez).until_cast();
    s.advance(1.5.s());
    s.observe(kez).has_effect(Ef::RAPTOR_DANCE).assert_false();
    s.observe_damage_since(m_cancel, foe)
        .by(Ab::RAPTOR_DANCE)
        .assert_eq(0);
}

/// The claw crosses 900 units at 3000 a second and Kez follows at 1800. Live 7029 slows the target
/// when the claw bites (0.27 s after the cast), not when Kez arrives (0.7 s).
#[test]
fn grappling_claw_slows_its_target_when_the_claw_bites() {
    let (mut s, [kez, foe]) = TestServer::arena([
        Seat::rad(HeroId::KEZ)
            .level(18)
            .learn(Ab::GRAPPLING_CLAW, 4)
            .passive(),
        Seat::dire(HeroId::LION)
            .east(900)
            .items([ItemId::HEART; 2])
            .passive(),
    ])
    .build();
    s.hero(kez).cast_on(Ab::GRAPPLING_CLAW, foe).until_cast();
    s.advance(1.s());
    s.observe(foe).move_speed.assert_eq(fx(100));

    s.hero(kez).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.advance(2.s());
    s.observe(foe).move_speed.assert_eq(fx(290));
    s.hero(kez).cast_on(Ab::GRAPPLING_CLAW, foe).until_cast();
    s.advance(400.ms());
    s.observe(foe).move_speed.assert_eq(fx(100));
}

/// Echo Slash steps 250 units onto a foe standing at 300. Live 7029 stops Kez in clear space
/// before it.
#[test]
fn echo_slash_stops_in_clear_space_before_a_foe() {
    let (mut s, [kez, foe]) = TestServer::arena([
        Seat::rad(HeroId::KEZ)
            .level(18)
            .learn(Ab::ECHO_SLASH, 4)
            .passive(),
        Seat::dire(HeroId::LION)
            .east(300)
            .items([ItemId::HEART; 2])
            .passive(),
    ])
    .facing_each_other()
    .build();
    s.hero(kez).cast(Ab::ECHO_SLASH).until_cast();
    s.advance(500.ms());
    s.observe(foe)
        .pos
        .assert_within(arena_east(300), Interval::data("unmoved", fx(0)..=fx(2)));
    s.observe(kez).pos.assert_within(
        arena_east(221),
        Interval::data("before Lion", fx(0)..=fx(2)),
    );
}

#[test]
fn raptor_dance_slashes_hit_through_windrun_evasion() {
    // Live Dota 7029: Raptor Dance slashes deal Pure damage (`kez_raptor_dance`) directly and
    // cannot miss through Windranger's 100% Windrun evasion.
    let (mut s, [kez, wr]) = TestServer::arena([
        Seat::rad(HeroId::KEZ)
            .level(20)
            .skills(&[(Ab::RAPTOR_DANCE, 3)])
            .item(ItemId::RAPIER),
        Seat::dire(HeroId::WINDRUNNER)
            .level(7)
            .east(150)
            .learn(Ab::WINDRUN, 4)
            .items([ItemId::HEART; 2]),
    ])
    .passive()
    .build();

    // Control: Raptor Dance hits Windranger when Windrun is NOT active.
    let m_ctrl = s.checkpoint();
    s.hero(kez).cast(Ab::RAPTOR_DANCE).until_cast();
    s.advance(1.8.s());
    s.observe_damage_since(m_ctrl, wr)
        .by_ability(Ab::RAPTOR_DANCE)
        .assert_in(Interval::data(
            "Control: Raptor Dance without Windrun",
            550..=750,
        ));

    // Activate 100% evasion Windrun and cast Raptor Dance -> still deals full Pure slash damage!
    s.hero(kez).refresh_hero(true, true);
    s.hero(wr)
        .set_pools(100, 100)
        .cast(Ab::WINDRUN)
        .until_cast();
    let m_wr = s.checkpoint();
    s.hero(kez).cast(Ab::RAPTOR_DANCE).until_cast();
    s.advance(1.8.s());
    s.observe_damage_since(m_wr, wr)
        .by_ability(Ab::RAPTOR_DANCE)
        .assert_in(Interval::data(
            "Raptor Dance slashes hit through 100% Windrun evasion",
            550..=750,
        ));
}

/// Kez of level 20 facing an enemy Lion, who as a ranged hero blocks no attack damage.
fn kez_and_lion(east: i32, skills: &[(Ab, u8)]) -> (TestServer, [SeatHandle; 2]) {
    let (mut s, seats) = TestServer::arena([
        Seat::rad(HeroId::KEZ).level(20).skills(skills),
        Seat::dire(HeroId::LION)
            .east(east)
            .level(20)
            .items([ItemId::HEART, ItemId::HEART]),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.advance(300.ms());
    (s, seats)
}

#[test]
#[ignore = "pv3 RED: Echo Slash carries a rooted Kez forward"]
fn echo_slash_does_not_carry_a_rooted_kez_forward() {
    let (mut s, [kez, lion]) = kez_and_lion(500, &[(Ab::ECHO_SLASH, 4)]);
    s.hero(kez).root_self(3.s());
    let mark = s.checkpoint();
    s.hero(kez).cast(Ab::ECHO_SLASH).until_cast();
    s.advance(200.ms());
    // The slash itself still goes out along its 800 line.
    s.observe_damage_since(mark, lion)
        .by_ability(Ab::ECHO_SLASH)
        .assert_gt(0);
    s.observe(kez).pos.assert_eq(ARENA_WEST);
}

#[test]
#[ignore = "pv3 RED: a stun on Kez does not break off his Kazurai Katana impale"]
fn kazurai_katana_impale_is_broken_off_when_kez_is_stunned() {
    let (mut s, [kez, lion]) = kez_and_lion(180, &[(Ab::KAZURAI_KATANA, 4)]);
    let mark = s.checkpoint();
    s.hero(kez).cast_on(Ab::KAZURAI_KATANA, lion).until_cast();
    s.advance(100.ms());
    s.hero(kez).stun_self(1.s());
    s.advance(1.s());
    s.observe_damage_since(mark, lion).total().assert_eq(0);
}

#[test]
#[ignore = "pv3 RED: a stop order breaks Raptor Dance's windup off"]
fn raptor_dance_windup_is_not_broken_off_by_a_stop_order() {
    // "Kez enters into an uncontrollable state for 1 second": no order reaches him meanwhile.
    let (mut s, [kez, lion]) = kez_and_lion(300, &[(Ab::RAPTOR_DANCE, 3)]);
    let mark = s.checkpoint();
    s.hero(kez).cast(Ab::RAPTOR_DANCE);
    s.advance(400.ms());
    s.hero(kez).stop();
    s.advance(1.5.s());
    s.observe_damage_since(mark, lion)
        .by_ability(Ab::RAPTOR_DANCE)
        .assert_gt(0);
}

#[test]
#[ignore = "pv3 RED: Linken's Sphere blocks Kazurai Katana's impale"]
fn kazurai_katana_impale_goes_through_linkens_sphere() {
    let (mut s, [kez, lion]) = TestServer::arena([
        Seat::rad(HeroId::KEZ)
            .level(20)
            .skills(&[(Ab::KAZURAI_KATANA, 4)]),
        Seat::dire(HeroId::LION)
            .east(180)
            .level(20)
            .items([ItemId::HEART, ItemId::LINKENS_SPHERE]),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.advance(300.ms());
    let mark = s.checkpoint();
    s.hero(kez).cast_on(Ab::KAZURAI_KATANA, lion).until_cast();
    s.hero(kez).hold();
    s.advance(800.ms());
    s.observe_damage_since(mark, lion).total().assert_gt(0);
}

#[test]
#[ignore = "pv3 RED: Lotus Orb casts Kazurai Katana's impale back at Kez"]
fn lotus_orb_does_not_reflect_kazurai_katana() {
    let (mut s, [kez, lion]) = TestServer::arena([
        Seat::rad(HeroId::KEZ)
            .level(20)
            .skills(&[(Ab::KAZURAI_KATANA, 4)]),
        Seat::dire(HeroId::LION)
            .east(180)
            .level(20)
            .items([ItemId::HEART, ItemId::LOTUS_ORB]),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.hero(lion).use_item_on(ItemId::LOTUS_ORB, lion);
    s.advance(300.ms());
    let mark = s.checkpoint();
    s.hero(kez).cast_on(Ab::KAZURAI_KATANA, lion).until_cast();
    s.hero(kez).hold();
    s.advance(800.ms());
    s.observe_damage_since(mark, lion).total().assert_gt(0);
    s.observe_damage_since(mark, kez).total().assert_eq(0);
}

#[test]
#[ignore = "pv3 RED: Kez drops out of Grappling Claw's flight when its target dies"]
fn grappling_claw_carries_kez_on_to_where_its_target_died() {
    let (mut s, [kez, lion, ally]) = TestServer::arena([
        Seat::rad(HeroId::KEZ)
            .level(20)
            .skills(&[(Ab::GRAPPLING_CLAW, 4)]),
        Seat::dire(HeroId::LION).east(800).level(10),
        Seat::rad(HeroId::AXE).offset(0, 900).level(20),
    ])
    .passive()
    .build();
    s.hero(kez).cast_on(Ab::GRAPPLING_CLAW, lion);
    s.wait_forced_move_within(kez, 1.s());
    s.hero(ally).hit(lion, 20_000, DamageKind::Pure);
    s.advance(1.s());
    s.observe(kez)
        .pos
        .assert_outside(ARENA_WEST, Fixed::from_int(550));
}

#[test]
#[ignore = "pv3 RED: Grappling Claw chases its target after it has bitten"]
fn grappling_claw_lands_where_its_target_was_when_it_bit() {
    // Live Kez flies to where the claw bit, 800 away, and lands short of it.
    let (mut s, [kez, lion]) = kez_and_lion(800, &[(Ab::GRAPPLING_CLAW, 4)]);
    s.hero(kez).cast_on(Ab::GRAPPLING_CLAW, lion);
    s.wait_forced_move_within(kez, 1.s());
    s.hero(lion).at(arena_offset(800, 1200));
    s.wait_forced_move_end_within(kez, 2.s());
    s.observe(kez).pos.assert_within(
        ARENA_WEST,
        Interval::data("800 and no further", Fixed::ZERO..=Fixed::from_int(800)),
    );
}
