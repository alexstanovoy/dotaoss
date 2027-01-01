//! Skywrath Mage Arcane Bolt, Concussive Shot, and Ancient Seal tests (build 7029).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, ItemSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::{facing_a_golem, quiet, sturdy};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, TestServer, arena_east, item,
};

use super::fx;

#[test]
fn arcane_bolt_ranks_mana_cd_non_disjointable_linkens_lotus_l10l_bkb_l25r_and_snapshot() {
    let (mut s, [sky, foe]) = TestServer::arena([
        Seat::rad(HeroId::SKYWRATH_MAGE)
            .level(25)
            .items([item("item_mystic_staff")])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(450)
            .level(1)
            .items([
                ItemId::HEART,
                ItemId::HEART,
                ItemId::LINKENS_SPHERE,
                ItemId::LOTUS_ORB,
                ItemId::MANTA,
                item("item_black_king_bar"),
            ])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // R1..R4 mana (70), CD (5/4/3/2s), and Linken's Sphere blocks R1 on impact.
    s.hero(sky).learn(Ab::ARCANE_BOLT, 1);
    s.set_mana(sky, 300);
    let m_lk = s.checkpoint();
    s.hero(sky).cast_on(Ab::ARCANE_BOLT, foe).until_cast();
    s.observe(sky)
        .mana
        .assert_in(Interval::data("Arcane Bolt R1 mana 70", 228..=233));
    s.observe(sky)
        .ability(Ab::ARCANE_BOLT)
        .cooldown
        .assert_in(Interval::data("Arcane Bolt R1 5s CD", 4.4.s()..=5.1.s()));
    s.advance(1.2.s());
    s.observe_damage_since(m_lk, foe).total().assert_eq(0);
    s.hero(foe)
        .move_item_to(ItemId::LINKENS_SPHERE, ItemSlot::of::<6>());
    s.advance(100.ms());

    for (cd_lo, cd_hi) in [(3.4, 4.1), (2.4, 3.1), (1.4, 2.1)] {
        s.hero(sky)
            .learn(Ab::ARCANE_BOLT, 1)
            .refresh_hero(true, true);
        s.set_mana(sky, 300);
        s.hero(sky).cast_on(Ab::ARCANE_BOLT, foe).until_cast();
        s.observe(sky)
            .mana
            .assert_in(Interval::data("Arcane Bolt mana 70", 228..=233));
        s.observe(sky)
            .ability(Ab::ARCANE_BOLT)
            .cooldown
            .assert_in(Interval::data("Arcane Bolt rank CD", cd_lo.s()..=cd_hi.s()));
        s.advance(1.1.s());
    }

    // NON-disjointable by Manta Style!
    s.hero(foe).set_pools(100, 100);
    s.hero(sky).refresh_hero(true, true);
    let m_manta = s.checkpoint();
    s.hero(sky).cast_on(Ab::ARCANE_BOLT, foe).until_cast();
    s.advance(300.ms()); // bolt in flight (450u / 500 u/s = 0.9s)
    s.hero(foe).use_item(ItemId::MANTA).until_cast();
    s.advance(1.0.s());
    s.observe_damage_since(m_manta, foe)
        .by(Ab::ARCANE_BOLT)
        .assert_in(Interval::data(
            "Arcane Bolt not disjointed by Manta",
            210..=320,
        ));
    let ill0 = s.illusion(foe, 0);
    let ill1 = s.illusion(foe, 1);
    s.hero(foe).destroy(ill0);
    s.hero(foe).destroy(ill1);

    // INT snapshot: cast R4 with Mystic Staff (+25 INT), backpack Mystic Staff mid-flight!
    s.hero(foe).at(arena_east(800)).set_pools(100, 100).hold(); // 800u -> 1.6s flight
    s.hero(sky).refresh_hero(true, true);
    let m_snap = s.checkpoint();
    s.hero(sky).cast_on(Ab::ARCANE_BOLT, foe).until_cast();
    s.advance(200.ms());
    s.hero(sky)
        .move_item_to(item("item_mystic_staff"), ItemSlot::of::<6>());
    s.advance(1.8.s());
    s.observe_damage_since(m_snap, foe)
        .by(Ab::ARCANE_BOLT)
        .assert_in(Interval::data(
            "Arcane Bolt snapshots INT at cast time (with Mystic Staff)",
            255..=315,
        ));

    // BKB WITHOUT L10L: Dota 7.42a deals 40% Magical damage through BKB (~99)!
    s.hero(foe).at(arena_east(450)).set_pools(100, 100).hold();
    s.hero(foe)
        .use_item(item("item_black_king_bar"))
        .until_cast();
    s.hero(sky).refresh_hero(true, true);
    let m_no_l10 = s.checkpoint();
    s.hero(sky).cast_on(Ab::ARCANE_BOLT, foe).until_cast();
    s.advance(1.3.s());
    s.observe_damage_since(m_no_l10, foe)
        .by(Ab::ARCANE_BOLT)
        .assert_in(Interval::data(
            "Arcane Bolt without L10L deals 40% Magical vs BKB (~99)",
            85..=115,
        ));

    // Learn L10L (+125 range -> 1000 & pierces BKB) + L25R (+1.5x INT -> 3.0x INT): hits BKB foe at 950u (~154)!
    s.hero(sky)
        .talent("special_bonus_unique_skywrath_6")
        .talent("special_bonus_unique_skywrath_2")
        .refresh_hero(true, true);
    s.hero(foe).at(arena_east(950)).hold();
    s.advance(100.ms());
    let m_bkb = s.checkpoint();
    s.hero(sky).cast_on(Ab::ARCANE_BOLT, foe).until_cast();
    s.advance(2.3.s());
    s.observe_damage_since(m_bkb, foe)
        .by(Ab::ARCANE_BOLT)
        .assert_in(Interval::data(
            "L10L+L25R Arcane Bolt pierces BKB at 950u (~154)",
            135..=175,
        ));
}

#[test]
fn arcane_bolt_lotus_reflection_uses_reflector_int() {
    // Live Dota 7029: Lotus Orb reflects Arcane Bolt using the reflector's (L1 Axe, 18 INT) INT
    // -> 150 + 1.5*18 = 177 raw * 0.532 = 94 minus 1 Scion barrier (51) = 43 dmg.
    // Skywrath's own bolt sent back whole would deal ~197 (200 INT -> 450 raw -> ~248 - 51).
    let (mut s, [sky, foe]) = TestServer::arena([
        Seat::rad(HeroId::SKYWRATH_MAGE)
            .level(25)
            .learn(Ab::ARCANE_BOLT, 4)
            .items([item("item_mystic_staff"), item("item_mystic_staff")])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::AXE)
            .east(450)
            .level(1)
            .items([ItemId::HEART, ItemId::HEART, ItemId::LOTUS_ORB])
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();
    let m = s.checkpoint();
    s.hero(sky).cast_on(Ab::ARCANE_BOLT, foe).until_cast();
    s.advance(2.2.s());

    // Control: Skywrath's primary Arcane Bolt deals high INT-scaled damage (~300) to Axe in both engines.
    s.observe_damage_since(m, foe)
        .by(Ab::ARCANE_BOLT)
        .assert_eq(299);
    // Reflected bolt uses Axe's 18 INT (177 raw, 94 past magic resistance, 43-44 past the Scion barrier of 51).
    s.observe_damage_since(m, sky)
        .by(Ab::ARCANE_BOLT)
        .assert_in(Interval::data(
            "reflected Arcane Bolt past magic resistance and Scion barrier (43 live rounding, 44 exact fraction)",
            43..=44,
        ));
}

#[test]
fn arcane_bolt_shard_vs_scepter_extra_bolts_and_secondary_interval_probe() {
    // Probes:
    // 1. Scepter WITHOUT Shard fires ONLY 1 bolt (foe2 takes 0).
    // 2. Shard fires extra bolts at foe2 within 500u (and Gleipnir widens 500 -> 575u to hit foe3 at 540u!).
    // 3. Checks `secondary_bolt_interval = 1` (unwired.txt): does Shard fire secondary bolts immediately at t=0 or delayed?
    let (mut s, [sky, foe1, foe2, foe3]) = TestServer::arena([
        Seat::rad(HeroId::SKYWRATH_MAGE)
            .level(15)
            .learn(Ab::ARCANE_BOLT, 4)
            .scepter()
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(300)
            .level(1)
            .items([ItemId::HEART; 2])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(550) // 250u from foe1 (inside 500u), 550u from sky (1.1s flight at 500 u/s)
            .level(1)
            .items([ItemId::HEART; 2])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(840) // 540u from foe1 (outside 500+24=524 bare, inside Gleipnir 575+24=599)
            .level(1)
            .items([ItemId::HEART; 2])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. Scepter WITHOUT Shard: ONLY foe1 is hit; foe2 takes 0!
    let m_sc = s.checkpoint();
    s.hero(sky).cast_on(Ab::ARCANE_BOLT, foe1).until_cast();
    s.advance(1.6.s());
    s.observe_damage_since(m_sc, foe1)
        .by(Ab::ARCANE_BOLT)
        .assert_in(Interval::data("Primary Arcane Bolt hits foe1", 170..=240));
    s.observe_damage_since(m_sc, foe2)
        .by(Ab::ARCANE_BOLT)
        .assert_eq(0);

    // 2. Grant Shard: cast at foe1 -> foe2 (250u from foe1) IS hit, foe3 (540u) takes 0 bare!
    // Check foe2 at t=1.35s (immediate launch from t=0 arrives at 550/500 = 1.1s; 1s stagger arrives at 2.1s!).
    s.hero(sky).shard().refresh_hero(true, true);
    s.hero(foe1).set_pools(100, 100);
    s.hero(foe2).set_pools(100, 100);
    s.advance(100.ms());
    let m_sh = s.checkpoint();
    s.hero(sky).cast_on(Ab::ARCANE_BOLT, foe1).until_cast();
    s.advance(1.35.s());
    s.observe_damage_since(m_sh, foe2)
        .by(Ab::ARCANE_BOLT)
        .assert_in(Interval::data(
            "Shard secondary bolt arrives by 1.35s (t=0 launch)",
            170..=240,
        ));
    s.advance(1.2.s());
    s.observe_damage_since(m_sh, foe3)
        .by(Ab::ARCANE_BOLT)
        .assert_eq(0);

    // 3. Gleipnir (+75 AoE) widens extra_bolt_search_radius 500 -> 575u -> now hits foe3 at 540u!
    s.hero(sky)
        .item(item("item_gungir"))
        .refresh_hero(true, true);
    s.hero(foe1).set_pools(100, 100);
    s.hero(foe2).set_pools(100, 100);
    s.hero(foe3).set_pools(100, 100);
    s.advance(100.ms());
    let m_gl = s.checkpoint();
    s.hero(sky).cast_on(Ab::ARCANE_BOLT, foe1).until_cast();
    s.advance(2.3.s());
    s.observe_damage_since(m_gl, foe3)
        .by(Ab::ARCANE_BOLT)
        .assert_in(Interval::data(
            "Gleipnir Shard extra bolt reaches foe3 at 540u",
            170..=260,
        ));

    // 4. Solo enemy with Shard: extra bolts NEVER double-hit the same primary target (still 1 bolt ~215)!
    s.hero(foe2).at(arena_east(1250)).hold();
    s.hero(foe3).at(arena_east(1380)).hold();
    s.hero(foe1).set_pools(100, 100);
    s.hero(sky).refresh_hero(true, true);
    s.advance(100.ms());
    let m_solo = s.checkpoint();
    s.hero(sky).cast_on(Ab::ARCANE_BOLT, foe1).until_cast();
    s.advance(1.6.s());
    s.observe_damage_since(m_solo, foe1)
        .by(Ab::ARCANE_BOLT)
        .assert_in(Interval::data(
            "Shard Arcane Bolt on solo enemy hits only once",
            180..=260,
        ));
}

#[test]
fn arcane_bolt_learns_l25r_midflight_probe() {
    // Probe: does learning L25R (+1.5x INT mult) while Arcane Bolt is in flight apply to the in-flight bolt?
    let (mut s, [sky, foe]) = TestServer::arena([
        Seat::rad(HeroId::SKYWRATH_MAGE)
            .level(25)
            .learn(Ab::ARCANE_BOLT, 4)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(800) // 800u / 500 u/s = 1.6s flight
            .level(1)
            .items([ItemId::HEART; 2])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Control: cast with 1.5x INT (L25 Sky INT 123 -> 150 + 185 = 335 raw * 0.726 = ~243).
    // If L25R learned mid-flight applies on impact: 150 + 369 = 519 raw * 0.726 = ~377!
    let m = s.checkpoint();
    s.hero(sky).cast_on(Ab::ARCANE_BOLT, foe).until_cast();
    s.advance(200.ms());
    s.hero(sky).talent("special_bonus_unique_skywrath_2");
    s.advance(1.8.s());
    s.observe_damage_since(m, foe)
        .by(Ab::ARCANE_BOLT)
        .assert_in(Interval::data(
            "In-flight Arcane Bolt after learning L25R (~243 vs ~377)",
            220..=270,
        ));
}

#[test]
fn concussive_shot_ranks_mana_cd_aoe_gleipnir_l15l_l20r_disjoint_dispel_scepter_and_empty_probe() {
    let (mut s, [sky, foe1, foe2]) = TestServer::arena([
        Seat::rad(HeroId::SKYWRATH_MAGE)
            .level(20)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .east(400)
            .level(1)
            .items([
                ItemId::HEART,
                ItemId::HEART,
                ItemId::MANTA,
                ItemId::LOTUS_ORB,
            ])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(710) // 310u from foe1 (outside 250+24=274 bare slow_radius, inside Gleipnir 325+24=349)
            .level(1)
            .items([ItemId::HEART; 2])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // R1..R4 mana (80/85/90/95) and CD (15/14/13/12s).
    for (mana, cd_lo, cd_hi) in [
        (80, 14.3, 15.1),
        (85, 13.3, 14.1),
        (90, 12.3, 13.1),
        (95, 11.3, 12.1),
    ] {
        s.hero(sky)
            .learn(Ab::CONCUSSIVE_SHOT, 1)
            .refresh_hero(true, true);
        s.set_mana(sky, 300);
        s.hero(sky).cast(Ab::CONCUSSIVE_SHOT).until_cast();
        s.observe(sky).mana.assert_in(Interval::data(
            "Concussive Shot mana",
            (300 - mana - 2)..=(300 - mana + 3),
        ));
        s.observe(sky)
            .ability(Ab::CONCUSSIVE_SHOT)
            .cooldown
            .assert_in(Interval::data(
                "Concussive Shot rank CD",
                cd_lo.s()..=cd_hi.s(),
            ));
        s.advance(1.0.s());
    }

    // Wait slow off, check R4 exact damage (300 * 0.73 = 219 on Pudge) & -40% slow (+6% Manta -> 280*0.66=184.8) & foe2 out of 250u slow_radius!
    s.advance(4.2.s());
    s.hero(foe1).set_pools(100, 100);
    s.hero(foe2).set_pools(100, 100);
    s.hero(sky).refresh_hero(true, true);
    let m_r4 = s.checkpoint();
    s.hero(sky).cast(Ab::CONCUSSIVE_SHOT).until_cast();
    s.advance(800.ms());
    s.observe_damage_since(m_r4, foe1)
        .by(Ab::CONCUSSIVE_SHOT)
        .assert_in(Interval::data(
            "R4 Concussive Shot 300 dmg on Pudge (~216..220)",
            210..=226,
        ));
    s.observe(foe1)
        .has_effect(Ef::CONCUSSIVE_SHOT_SLOW)
        .assert_true();
    s.observe_damage_since(m_r4, foe2)
        .by(Ab::CONCUSSIVE_SHOT)
        .assert_eq(0);

    // Basic Dispel (Lotus Orb) clears Concussive Shot slow!
    s.hero(foe1)
        .use_item_on(ItemId::LOTUS_ORB, foe1)
        .until_cast();
    s.advance(100.ms());
    s.observe(foe1)
        .has_effect(Ef::CONCUSSIVE_SHOT_SLOW)
        .assert_false();
    s.advance(6.2.s());

    // Manta Style disjoints Concussive Shot!
    s.hero(foe1).at(arena_east(650)).set_pools(100, 100).hold(); // 650u / 800 u/s = 0.81s flight
    s.hero(sky).refresh_hero(true, true);
    let m_disj = s.checkpoint();
    s.hero(sky).cast(Ab::CONCUSSIVE_SHOT).until_cast();
    s.advance(250.ms());
    s.hero(foe1).use_item(ItemId::MANTA).until_cast();
    s.advance(1.0.s());
    s.observe_damage_since(m_disj, foe1)
        .by(Ab::CONCUSSIVE_SHOT)
        .assert_eq(0);
    let ill0 = s.illusion(foe1, 0);
    let ill1 = s.illusion(foe1, 1);
    s.hero(foe1).destroy(ill0);
    s.hero(foe1).destroy(ill1);

    // Empty-cast probe BEFORE Gleipnir (launch_radius = 1600, both foes >= 1650u away on y=5000):
    // Verify casting Concussive Shot with no target in range still puts it on 12s CD!
    s.hero(sky)
        .at(arena_east(-350))
        .hold()
        .refresh_hero(true, true);
    s.hero(foe1).at(arena_east(1300)).hold(); // 1650u > 1600+24=1624u
    s.hero(foe2).at(arena_east(1380)).hold(); // 1730u > 1624u
    s.advance(100.ms());
    s.hero(sky).cast(Ab::CONCUSSIVE_SHOT).until_cast();
    s.observe(sky)
        .ability(Ab::CONCUSSIVE_SHOT)
        .cooldown
        .assert_in(Interval::data(
            "Empty Concussive Shot still goes on 12s CD",
            11.3.s()..=12.1.s(),
        ));

    // Gleipnir widens slow_radius 250 -> 325u (splashes foe2 at 310u from foe1)!
    s.hero(sky).at(ARENA_WEST).hold();
    s.hero(foe1).at(arena_east(400)).set_pools(100, 100).hold();
    s.hero(foe2).at(arena_east(710)).set_pools(100, 100).hold();
    s.hero(sky)
        .item(item("item_gungir"))
        .refresh_hero(true, true);
    s.advance(100.ms());
    let m_gl = s.checkpoint();
    s.hero(sky).cast(Ab::CONCUSSIVE_SHOT).until_cast();
    s.advance(800.ms());
    s.observe_damage_since(m_gl, foe2)
        .by(Ab::CONCUSSIVE_SHOT)
        .assert_in(Interval::data(
            "Gleipnir slow_radius splashes foe2 at 310u",
            200..=240,
        ));
    s.advance(4.2.s());

    // L15L (+25% slow -> -65%) + L20R (global launch hits 1730u!) + Scepter (2nd shot at foe2 within 575u, outside 373u splash)!
    s.hero(sky)
        .talent("special_bonus_unique_skywrath_concussive_shot_slow")
        .talent("special_bonus_unique_skywrath_4")
        .scepter()
        .refresh_hero(true, true);
    s.hero(sky).at(arena_east(-350)).hold();
    s.hero(foe1).at(arena_east(1380)).set_pools(100, 100).hold(); // 1730u from sky
    s.hero(foe2).at(arena_east(930)).set_pools(100, 100).hold(); // 450u from foe1: outside 373u splash, inside 575u Scepter!
    s.advance(100.ms());
    let m_glob = s.checkpoint();
    s.hero(sky).cast(Ab::CONCUSSIVE_SHOT).until_cast();
    s.advance(2.6.s()); // 1720 / 800 = 2.15s flight
    s.observe(foe1)
        .has_effect(Ef::CONCUSSIVE_SHOT_SLOW)
        .assert_true();
    s.observe(foe2)
        .has_effect(Ef::CONCUSSIVE_SHOT_SLOW)
        .assert_true();
    // Pudge with Manta (+6% MS) and -65% slow: 280 * (1 + 0.06 - 0.65) = 114.8 MS!
    s.observe(foe1).move_speed.assert_in(Interval::data(
        "L15L -65% Concussive Shot slow + 6% Manta (~114.8)",
        fx(110)..=fx(120),
    ));
    s.observe_damage_since(m_glob, foe1)
        .by(Ab::CONCUSSIVE_SHOT)
        .assert_in(Interval::data(
            "L20R global Concussive Shot hits foe1",
            205..=235,
        ));
    let _ = ARENA_WEST;
}

#[test]
fn ancient_seal_ranks_mana_cd_duration_l15r_l20l_dispel_bkb_linkens_lotus_and_scepter() {
    let (mut s, [sky, foe1, foe2]) = TestServer::arena([
        Seat::rad(HeroId::SKYWRATH_MAGE)
            .level(20)
            .items([ItemId::DAGON])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(450)
            .level(1)
            .items([
                ItemId::HEART,
                ItemId::HEART,
                ItemId::LINKENS_SPHERE,
                ItemId::LOTUS_ORB,
                item("item_black_king_bar"),
            ])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(750) // 300u from foe1 (inside Scepter 500u)
            .level(1)
            .items([ItemId::HEART; 2])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Linken's Sphere blocks Ancient Seal on R1!
    s.hero(sky).learn(Ab::ANCIENT_SEAL, 1);
    s.set_mana(sky, 300);
    s.hero(sky).cast_on(Ab::ANCIENT_SEAL, foe1).until_cast();
    s.observe(sky)
        .mana
        .assert_in(Interval::data("Ancient Seal R1 mana 80", 218..=223));
    s.observe(sky)
        .ability(Ab::ANCIENT_SEAL)
        .cooldown
        .assert_in(Interval::data("Ancient Seal 14s CD", 13.3.s()..=14.1.s()));
    s.observe(foe1).silenced.assert_false();
    s.hero(foe1)
        .move_item_to(ItemId::LINKENS_SPHERE, ItemSlot::of::<6>());
    s.advance(100.ms());

    // R2..R4 mana (90/100/110) and CD (14s); dispel before R4 so R4 applies fresh -28% MR.
    for mana in [90, 100] {
        s.hero(sky)
            .learn(Ab::ANCIENT_SEAL, 1)
            .refresh_hero(true, true);
        s.set_mana(sky, 300);
        s.hero(sky).cast_on(Ab::ANCIENT_SEAL, foe1).until_cast();
        s.observe(sky).mana.assert_in(Interval::data(
            "Ancient Seal rank mana",
            (300 - mana - 2)..=(300 - mana + 3),
        ));
        s.observe(foe1).silenced.assert_true();
    }
    // Wait R3 Ancient Seal (5s) off so R4 applies fresh -28% MR cleanly (not Valve OnRefresh).
    s.advance(5.2.s());
    s.observe(foe1).silenced.assert_false();
    s.hero(sky)
        .learn(Ab::ANCIENT_SEAL, 1)
        .refresh_hero(true, true);
    s.set_mana(sky, 300);
    s.hero(sky).cast_on(Ab::ANCIENT_SEAL, foe1).until_cast();
    s.observe(sky)
        .mana
        .assert_in(Interval::data("Ancient Seal R4 mana 110", 188..=193));
    s.observe(foe1).silenced.assert_true();

    // R4 MR reduction (-28%): Lion L1 has ~27.4% MR -> 1 - 0.726*1.28 = 7.07% MR -> Dagon 400 deals ~372 (vs bare ~290)!
    let m_r4 = s.checkpoint();
    s.hero(sky).use_item_on(ItemId::DAGON, foe1).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_r4, foe1)
        .total()
        .assert_in(Interval::data(
            "R4 Ancient Seal -28% MR Dagon (~372)",
            358..=385,
        ));

    // Basic Dispel (Lotus Orb self-cast) removes Ancient Seal!
    s.hero(foe1)
        .use_item_on(ItemId::LOTUS_ORB, foe1)
        .until_cast();
    s.advance(100.ms());
    s.observe(foe1).silenced.assert_false();

    // Lotus Orb active reflects Ancient Seal onto Skywrath (silencing Skywrath)!
    s.hero(sky).refresh_hero(true, true);
    s.hero(sky).cast_on(Ab::ANCIENT_SEAL, foe1).until_cast();
    s.advance(150.ms());
    s.observe(sky).silenced.assert_true();
    s.advance(6.2.s()); // wait silence & Lotus off
    s.observe(sky).silenced.assert_false();

    // BKB blocks Ancient Seal!
    s.hero(foe1)
        .use_item(item("item_black_king_bar"))
        .until_cast();
    s.hero(sky).refresh_hero(true, true);
    s.hero(sky)
        .try_cast_on(Ab::ANCIENT_SEAL, foe1)
        .allow_rejected();
    s.advance(300.ms());
    s.observe(foe1).silenced.assert_false();
    s.advance(9.2.s()); // BKB off

    // L15R (-5s CD -> 9s) + L20L (-8% MR -> -36%) + Scepter (seals foe2 within 500u)!
    s.hero(sky)
        .talent("special_bonus_unique_skywrath")
        .talent("special_bonus_unique_skywrath_3")
        .scepter()
        .refresh_hero(true, true);
    s.hero(foe1).set_pools(100, 100);
    s.advance(100.ms());
    s.hero(sky).cast_on(Ab::ANCIENT_SEAL, foe1).until_cast();
    s.observe(sky)
        .ability(Ab::ANCIENT_SEAL)
        .cooldown
        .assert_in(Interval::data("L15R Ancient Seal 9s CD", 8.3.s()..=9.1.s()));
    s.observe(foe1).silenced.assert_true();
    s.observe(foe2).silenced.assert_true();
    // -36% MR: 1 - 0.726*1.36 = 1.26% MR -> Dagon 400 deals ~395!
    let m_l20 = s.checkpoint();
    s.hero(sky).use_item_on(ItemId::DAGON, foe1).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_l20, foe1)
        .total()
        .assert_in(Interval::data(
            "L20L Ancient Seal -36% MR Dagon (~395)",
            380..=406,
        ));
}

#[test]
fn concussive_shot_targets_solo_debuff_immune_enemy_hero() {
    // Live Dota 7029: when the only visible enemy hero in range has BKB active, Concussive Shot
    // still launches at them and deals reduced Magical damage through BKB's 60% MR (~87 on L1 Lion).
    let (mut s, [sky, foe]) = TestServer::arena([
        Seat::rad(HeroId::SKYWRATH_MAGE)
            .level(10)
            .learn(Ab::CONCUSSIVE_SHOT, 4)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(400)
            .level(1)
            .items([ItemId::HEART, ItemId::HEART, item("item_black_king_bar")])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Control: bare Lion takes full R4 Concussive Shot damage (~218).
    let m_ctrl = s.checkpoint();
    s.hero(sky).cast(Ab::CONCUSSIVE_SHOT).until_cast();
    s.advance(900.ms());
    s.observe_damage_since(m_ctrl, foe)
        .by(Ab::CONCUSSIVE_SHOT)
        .assert_in(Interval::data(
            "Control: bare L1 Lion takes R4 Concussive Shot (~218)",
            205..=230,
        ));

    // Solo BKB'd Lion still gets targeted and takes 40% Magical damage through BKB (~87).
    s.hero(sky).refresh_hero(true, true);
    s.hero(foe)
        .dispel(false, false)
        .use_item(item("item_black_king_bar"))
        .until_cast();
    s.advance(100.ms());
    let m_bkb = s.checkpoint();
    s.hero(sky).cast(Ab::CONCUSSIVE_SHOT).until_cast();
    s.advance(900.ms());
    s.observe(foe).debuff_immune.assert_true();
    s.observe_damage_since(m_bkb, foe)
        .by(Ab::CONCUSSIVE_SHOT)
        .assert_in(Interval::data(
            "Solo BKB'd enemy hero takes reduced R4 Concussive Shot (~87)",
            78..=96,
        ));
}

#[test]
#[ignore = "pv3 RED: Concussive Shot flies past an illusion to the hero behind it (live; dotaoss strikes the illusion)"]
fn concussive_shot_flies_past_an_illusion_to_the_hero_behind_it() {
    // Live: an illusion 500 away is passed over for the hero 1000 away, for a creep if there is no
    // hero, and with nobody else about no shot leaves at all.
    let (mut s, [mage, axe]) = TestServer::arena([
        quiet(
            Seat::rad(HeroId::SKYWRATH_MAGE)
                .level(20)
                .learn(Ab::CONCUSSIVE_SHOT, 4),
        ),
        sturdy(HeroId::AXE, 500).item(ItemId::MANTA),
    ])
    .build();
    s.hero(axe).use_item(ItemId::MANTA).until_completed();
    s.advance(300.ms());
    let (near, far) = (s.illusion(axe, 0), s.illusion(axe, 1));
    s.unit(far).at(arena_east(1500)).hold();
    s.unit(near).at(arena_east(500)).hold();
    s.hero(axe).at(arena_east(1000)).hold();
    s.advance(100.ms());
    let shot = s.checkpoint();
    s.hero(mage).cast(Ab::CONCUSSIVE_SHOT).until_cast();
    s.advance(2.s());
    s.observe_damage_since(shot, axe)
        .by(Ab::CONCUSSIVE_SHOT)
        .assert_gt(0);
}

/// Skywrath Mage with both upgrades, Axe 300 away, and Lina with Linken's Sphere 150 behind him.
fn mage_axe_and_warded_lina() -> (TestServer, [SeatHandle; 3]) {
    TestServer::arena([
        quiet(
            Seat::rad(HeroId::SKYWRATH_MAGE)
                .level(20)
                .skills(&[(Ab::ARCANE_BOLT, 4), (Ab::ANCIENT_SEAL, 4)])
                .shard()
                .scepter(),
        ),
        sturdy(HeroId::AXE, 300),
        sturdy(HeroId::LINA, 450).item(ItemId::LINKENS_SPHERE),
    ])
    .build()
}

#[test]
#[ignore = "pv3 RED: Linken's Sphere blocks the Shard's second Arcane Bolt (live 0; dotaoss 183)"]
fn arcane_bolt_of_the_shard_is_blocked_by_linkens_sphere() {
    // Live: the second bolt spends the Sphere (13.4 s of cooldown left) and does no damage.
    let (mut s, [mage, axe, lina]) = mage_axe_and_warded_lina();
    let cast = s.checkpoint();
    s.hero(mage).cast_on(Ab::ARCANE_BOLT, axe).until_cast();
    s.advance(2.s());
    // Control: the aimed bolt lands.
    s.observe_damage_since(cast, axe)
        .by(Ab::ARCANE_BOLT)
        .assert_gt(0);
    s.observe_damage_since(cast, lina)
        .by(Ab::ARCANE_BOLT)
        .assert_eq(0);
}

#[test]
#[ignore = "pv3 RED: Linken's Sphere blocks the Scepter's second Ancient Seal (live no silence; dotaoss silenced)"]
fn ancient_seal_of_the_scepter_is_blocked_by_linkens_sphere() {
    // Live: the second seal spends the Sphere (13.9 s of cooldown left) and silences nobody.
    let (mut s, [mage, axe, lina]) = mage_axe_and_warded_lina();
    s.hero(mage).cast_on(Ab::ANCIENT_SEAL, axe).until_cast();
    s.advance(100.ms());
    s.observe(axe).silenced.assert_true();
    s.observe(lina).silenced.assert_false();
}

#[test]
#[ignore = "pv3 RED: the Scepter's second Ancient Seal goes on past a Linken's Sphere on the first target (live silenced; dotaoss nobody)"]
fn ancient_seal_of_the_scepter_seals_beside_a_target_whose_linkens_sphere_blocked_it() {
    // Live: Linken's Sphere on the one aimed at stops his seal alone.
    let (mut s, [mage, axe, lina]) = mage_axe_and_warded_lina();
    s.hero(mage).cast_on(Ab::ANCIENT_SEAL, lina).until_cast();
    s.advance(100.ms());
    s.observe(lina).silenced.assert_false();
    s.observe(axe).silenced.assert_true();
}

#[test]
#[ignore = "pv3 RED: Ancient Seal leaves the magic resistance of a Golem alone (live 268 from a Dagon; dotaoss 344)"]
fn ancient_seal_leaves_the_magic_resistance_of_a_golem_alone() {
    // Live: a Golem keeps its 33% and a Familiar its 35%, as the tooltip says of creeps. Heroes and
    // the Spirit Bear lose theirs.
    let mage = Seat::rad(HeroId::SKYWRATH_MAGE)
        .learn(Ab::ANCIENT_SEAL, 4)
        .item(ItemId::DAGON);
    let (mut s, mage, golem) = facing_a_golem(mage);
    s.hero(mage).cast_on(Ab::ANCIENT_SEAL, golem).until_cast();
    s.advance(100.ms());
    // Control: it is silenced.
    s.observe(golem).silenced.assert_true();
    let burst = s.checkpoint();
    s.hero(mage).use_item_on(ItemId::DAGON, golem).until_cast();
    s.advance(200.ms());
    s.observe_damage_since(burst, golem)
        .by_item(ItemId::DAGON)
        .assert_eq(400 * 67 / 100);
}
