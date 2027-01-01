//! Multicast (R) tests for Ogre Magi: deterministic 100% 2x+ Multicast at high STR + L25L (+10%)
//! across Fireblast, Bloodlust, Fire Shield (skipping already-shielded Ogre), Dagon item multicast
//! (never double-hits a single enemy, splashes to a 2nd enemy), Break suppression, and L25R 17%
//! Fireblast proc on attack (n=45, p=0.17, >3σ).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east, arena_offset};

#[test]
fn multicast_high_str_100pct_spells_items_shield_skip_and_break() {
    let (mut s, [ogre, ally, foe1, foe2]) = TestServer::arena([
        Seat::rad(HeroId::OGRE_MAGI)
            .level(30)
            .skills(&[(Ab::FIREBLAST, 4), (Ab::BLOODLUST, 4), (Ab::MULTICAST, 3)])
            .talent(TalentSlot::of::<6>()) // L25L: +10% Multicast chance
            .items([ItemId::HEART; 4]) // 142 + 4*35 = 282 STR -> +17% -> 75+10+17 = 102% (>=2x guaranteed!)
            .item(ItemId::DAGON)
            .shard()
            .passive(),
        Seat::rad(HeroId::SVEN).east(-250).passive(),
        Seat::dire(HeroId::PUDGE)
            .east(350)
            .level(20)
            .items([ItemId::HEART; 3])
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .at(arena_offset(350, 200))
            .level(20)
            .items([ItemId::HEART; 3])
            .passive(),
    ])
    .build();

    // 1. Fireblast with >=100% 2x Multicast deals 2..=4 hits (2..4 * 173 = 346..692 on L20 Pudge).
    let m_fb = s.checkpoint();
    s.hero(ogre).cast_on(Ab::FIREBLAST, foe1).until_cast();
    s.advance(2.2.s());
    s.observe_damage_since(m_fb, foe1)
        .by_ability(Ab::FIREBLAST)
        .assert_in(Interval::data(
            "100% 2x+ Multicast Fireblast (2..4 hits)",
            335..=720,
        ));

    // 2. Bloodlust cast on Ogre multicasts onto nearby ally Sven!
    s.hero(ogre)
        .cast_on(Ab::BLOODLUST, ogre)
        .until_effect(ogre, Ef::BLOODLUST);
    s.advance(1.5.s());
    s.observe(ally).has_effect(Ef::BLOODLUST).assert_true();

    // 3. Fire Shield cast on ally multicasts onto Ogre!
    s.hero(ogre)
        .cast_on(Ab::FIRE_SHIELD, ally)
        .until_effect(ally, Ef::FIRE_SHIELD);
    s.advance(1.5.s());
    s.observe(ogre).has_effect(Ef::FIRE_SHIELD).assert_true();

    // 4. Dagon item multicast hits foe1 ONCE (never double-hits primary!) and splashes onto foe2!
    let m_dag = s.checkpoint();
    s.hero(ogre).use_item_on(ItemId::DAGON, foe1).until_cast();
    s.advance(2.2.s());
    // L20 Pudge (~30.8% MR): 1 Dagon 1 hit (400 raw) = ~277.
    s.observe_damage_since(m_dag, foe1)
        .total()
        .assert_in(Interval::data(
            "Dagon Multicast hits primary foe1 exactly once (~277)",
            265..=295,
        ));
    s.observe_damage_since(m_dag, foe2)
        .total()
        .assert_in(Interval::data(
            "Dagon Multicast splashes onto foe2 (~277)",
            265..=295,
        ));

    // 5. Break completely suppresses Multicast: Fireblast hits ONCE (~173), Dagon hits ONLY foe1 (foe2 = 0)!
    s.hero(foe1)
        .at(arena_east(350))
        .hold()
        .refresh_hero(true, true);
    s.hero(foe2).refresh_hero(true, true);
    s.apply_silver_edge_break(ogre);
    s.observe(ogre).broken.assert_true();
    s.hero(ogre).refresh_hero(true, true);
    let m_brk_fb = s.checkpoint();
    s.hero(ogre).cast_on(Ab::FIREBLAST, foe1).until_cast();
    s.advance(2.2.s());
    s.observe_damage_since(m_brk_fb, foe1)
        .by_ability(Ab::FIREBLAST)
        .assert_in(Interval::data(
            "Broken Ogre Fireblast hits exactly once (~173)",
            168..=180,
        ));

    s.apply_silver_edge_break(ogre);
    s.hero(ogre).refresh_hero(true, true);
    let m_brk_dag = s.checkpoint();
    s.hero(ogre).use_item_on(ItemId::DAGON, foe1).until_cast();
    s.advance(2.2.s());
    s.observe_damage_since(m_brk_dag, foe2).total().assert_eq(0);
}

#[test]
fn multicast_l25r_attack_fireblast_proc_and_break() {
    // L25R (TalentSlot::of::<7>()): 17% chance on attack to proc Fireblast.
    // With 4x Moon Shard (~3.5 attacks/s) over 14s -> n >= 45 attacks (p=0.17, μ=7.65, σ=2.52, P(>=1) > 99.98%).
    let (mut s, [ogre, foe]) = TestServer::arena([
        Seat::rad(HeroId::OGRE_MAGI)
            .level(25)
            .learn(Ab::FIREBLAST, 4)
            .talent(TalentSlot::of::<7>())
            .items(["item_moon_shard"; 4])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .east(140)
            .level(30)
            .items([ItemId::HEART; 6])
            .passive(),
    ])
    .build();

    let m = s.checkpoint();
    s.hero(ogre).attack(foe);
    s.advance(14.0.s());
    s.hero(ogre).stop();
    // At least 1 Fireblast proc (~168 on L30 Pudge) across ~45 attacks (n=45, p=0.17, >3σ).
    s.observe_damage_since(m, foe)
        .by_ability(Ab::FIREBLAST)
        .assert_in(Interval::data(
            "L25R 17% Fireblast attack proc over ~45 attacks (n=45, p=0.17, >3σ)",
            150..=4500,
        ));
}

#[test]
fn multicast_l25r_attack_fireblast_proc_is_not_breakable() {
    // Live Dota 7029: Break takes nothing of a talent: 13 Fireblasts in 76 swings, broken or not.
    // 14 s of four Moon Shards are ~45 swings at 17%: none at all once in 4000 runs.
    let (mut s, [ogre, foe]) = TestServer::arena([
        Seat::rad(HeroId::OGRE_MAGI)
            .level(25)
            .learn(Ab::FIREBLAST, 4)
            .talent(TalentSlot::of::<7>())
            .items(["item_moon_shard"; 4])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .east(140)
            .level(30)
            .items([ItemId::HEART; 6])
            .passive(),
    ])
    .build();
    s.hero(ogre).break_passives(20.s());
    s.advance(100.ms());
    let m = s.checkpoint();
    s.hero(ogre).attack(foe);
    s.advance(14.0.s());
    s.observe(ogre).broken.assert_true();
    s.hero(ogre).stop();
    s.observe_damage_since(m, foe)
        .by_ability(Ab::FIREBLAST)
        .assert_in(Interval::data(
            "17% Fireblast attack procs of a broken Ogre over ~45 attacks",
            150..=4500,
        ));
}

#[test]
fn multicast_repeats_euls_scepter_on_enemies() {
    // L30 Ogre Magi + 3x Heart (STR > 200) + R3 Multicast has 100% >=2x Multicast.
    // Control: Dagon 1 multicasts onto e2 in both engines.
    // Probe: Eul's Scepter cast on enemy e1 ALSO multicasts Cyclone onto nearby enemy e2 on live 7029!
    let (mut s, [ogre, e1, e2]) = TestServer::arena([
        Seat::rad(HeroId::OGRE_MAGI)
            .level(30)
            .learn(Ab::MULTICAST, 3)
            .items([
                "item_heart",
                "item_heart",
                "item_heart",
                "item_cyclone",
                "item_dagon",
            ]),
        Seat::dire(HeroId::PUDGE).east(250).item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE)
            .offset(250, 200)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // Positive control: Dagon 1 multicasts onto e2 in both engines.
    let m_dag = s.checkpoint();
    s.hero(ogre).use_item_on("item_dagon", e1).until_cast();
    s.advance(1.2.s());
    s.observe_damage_since(m_dag, e2)
        .by_item("item_dagon")
        .assert_in(Interval::data(
            "Control: Dagon 1 multicasts onto e2",
            250..=320,
        ));

    // Probe: Eul's Scepter cast on enemy e1 multicasts Cyclone onto e2!
    s.hero(ogre).use_item_on("item_cyclone", e1).until_cast();
    s.advance(900.ms());
    s.observe(e1).invulnerable.assert_true();
    s.observe(e2).invulnerable.assert_true();
}

#[test]
fn multicast_repeats_ethereal_blade_on_enemies() {
    // Live Dota 7029: Ethereal Blade cast on enemy e1 multicasts onto nearby enemy e2!
    let (mut s, [ogre, e1, e2]) = TestServer::arena([
        Seat::rad(HeroId::OGRE_MAGI)
            .level(30)
            .learn(Ab::MULTICAST, 3)
            .items([
                "item_heart",
                "item_heart",
                "item_heart",
                "item_ethereal_blade",
            ]),
        Seat::dire(HeroId::PUDGE).east(250).item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE)
            .offset(250, 200)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    s.hero(ogre)
        .use_item_on("item_ethereal_blade", e1)
        .until_cast();
    s.advance(1.2.s());
    // Control: primary target e1 turns Ethereal in both engines.
    s.observe(e1).ethereal.assert_true();
    // Probe: secondary target e2 ALSO turns Ethereal via Multicast!
    s.observe(e2).ethereal.assert_true();
}

#[test]
fn multicast_repeats_force_staff_on_enemies() {
    // Live Dota 7029: Force Staff cast on enemy e1 multicasts onto nearby enemy e2, pushing both 600u!
    let (mut s, [ogre, e1, e2]) = TestServer::arena([
        Seat::rad(HeroId::OGRE_MAGI)
            .level(30)
            .learn(Ab::MULTICAST, 3)
            .items(["item_heart", "item_heart", "item_heart", "item_force_staff"]),
        Seat::dire(HeroId::PUDGE).east(250).item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE)
            .offset(250, 200)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // Face both targets east so Force Staff pushes them 600u east (250 -> 850).
    s.hero(e1).face_toward(dotaoss_testkit::arena_east(900));
    s.hero(e2)
        .face_toward(dotaoss_testkit::arena_offset(900, 200));
    s.advance(100.ms());
    s.hero(ogre)
        .use_item_on("item_force_staff", e1)
        .until_cast();
    s.advance(1.5.s());
    // Control: primary target e1 was pushed 600u east (to ~850) in both engines.
    s.observe(e1).pos.assert_within(
        dotaoss_testkit::arena_east(850),
        Interval::data(
            "Control: Force Staff pushes primary e1 600u east",
            dotaoss_proto::Fixed::ZERO..=dotaoss_proto::Fixed::from_int(150),
        ),
    );
    // Probe: secondary target e2 was ALSO pushed 600u east (to ~(850, 200)) by Multicast!
    s.observe(e2).pos.assert_within(
        dotaoss_testkit::arena_offset(850, 200),
        Interval::data(
            "Force Staff Multicast pushes secondary e2 600u east",
            dotaoss_proto::Fixed::ZERO..=dotaoss_proto::Fixed::from_int(150),
        ),
    );
}

#[test]
fn linkens_blocks_fireblast_and_prevents_multicast_waves() {
    // Live Dota 7029: when Linken's Sphere blocks Fireblast at cast, Multicast does not fire
    // additional waves (0 damage even with 100% Multicast).
    let (mut s, [ogre, foe]) = TestServer::arena([
        Seat::rad(HeroId::OGRE_MAGI)
            .level(30)
            .learn(Ab::FIREBLAST, 4)
            .learn(Ab::MULTICAST, 3)
            .items(["item_heart", "item_heart", "item_heart", "item_heart"]),
        Seat::dire(HeroId::PUDGE)
            .east(250)
            .item("item_sphere")
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    let m = s.checkpoint();
    s.hero(ogre).cast_on(Ab::FIREBLAST, foe).until_cast();
    s.observe(foe)
        .item("item_sphere")
        .cooldown
        .assert_in(Interval::data(
            "Linken's popped on Fireblast",
            13.0.s()..=14.1.s(),
        ));
    s.advance(2.2.s());
    s.observe_damage_since(m, foe)
        .by_ability(Ab::FIREBLAST)
        .assert_eq(0);
}

#[test]
fn multicast_item_secondary_target_triggers_linkens_sphere() {
    // Live Dota 7029 & dotaoss: multicasted Dagon 1 on a secondary enemy triggers Linken's Sphere
    // (0 damage, 14s CD) while primary target takes normal Dagon 1 damage (~292).
    let (mut s, [ogre, e1, e2_lnk]) = TestServer::arena([
        Seat::rad(HeroId::OGRE_MAGI)
            .level(30)
            .learn(Ab::MULTICAST, 3)
            .talent(TalentSlot::of::<6>())
            .items([
                ItemId::HEART,
                ItemId::HEART,
                ItemId::HEART,
                ItemId::HEART,
                ItemId::DAGON,
            ]),
        Seat::dire(HeroId::PUDGE).east(250).item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE)
            .offset(250, 180)
            .items(["item_sphere", "item_heart"]),
    ])
    .passive()
    .build();

    let m = s.checkpoint();
    s.hero(ogre).use_item_on("item_dagon", e1).until_cast();
    s.advance(1.2.s());
    s.observe_damage_since(m, e1)
        .by_item("item_dagon")
        .assert_in(Interval::data(
            "Control: primary e1 took Dagon 1",
            275..=305,
        ));
    s.observe_damage_since(m, e2_lnk)
        .by_item("item_dagon")
        .assert_eq(0);
    s.observe(e2_lnk)
        .item("item_sphere")
        .cooldown
        .assert_in(Interval::data(
            "Secondary Linken's popped on multicasted Dagon",
            12.0.s()..=14.1.s(),
        ));
}

#[test]
fn multicast_item_secondary_target_does_not_reflect_off_lotus_orb() {
    // Live Dota 7029 & dotaoss: a multicasted Dagon 1 hitting a Lotus Orb-shielded secondary
    // target damages that target (~292) without reflecting back onto Ogre Magi (0 dmg).
    let (mut s, [ogre, e1, e_lotus]) = TestServer::arena([
        Seat::rad(HeroId::OGRE_MAGI)
            .level(30)
            .learn(Ab::MULTICAST, 3)
            .talent(TalentSlot::of::<6>())
            .items([
                ItemId::HEART,
                ItemId::HEART,
                ItemId::HEART,
                ItemId::HEART,
                ItemId::DAGON,
            ]),
        Seat::dire(HeroId::PUDGE).east(250).item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE)
            .offset(250, 180)
            .items(["item_lotus_orb", "item_heart"]),
    ])
    .passive()
    .build();

    s.hero(e_lotus)
        .use_item_on("item_lotus_orb", e_lotus)
        .until_cast();
    let m = s.checkpoint();
    s.hero(ogre).use_item_on("item_dagon", e1).until_cast();
    s.advance(1.2.s());
    // Positive controls: both primary e1 and secondary e_lotus take Dagon 1 damage (~292).
    s.observe_damage_since(m, e1)
        .by_item("item_dagon")
        .assert_in(Interval::data(
            "Control: primary e1 took Dagon 1",
            275..=305,
        ));
    s.observe_damage_since(m, e_lotus)
        .by_item("item_dagon")
        .assert_in(Interval::data(
            "Control: secondary e_lotus hit by multicasted Dagon",
            275..=305,
        ));
    // Secondary item multicast waves do not reflect off Lotus Orb onto Ogre.
    s.observe_damage_since(m, ogre)
        .by_item("item_dagon")
        .assert_eq(0);
}

#[test]
fn multicast_item_search_radius_extends_with_aether_lens() {
    // Dagon 1 base cast range is 650; item Multicast searches within cast_range + 600 = 1250u.
    // On live Dota 7029, Aether Lens (+200 cast range) extends item Multicast search to 1450u so
    // an enemy at 1350u IS hit (~292), whereas `dotaoss` omits cast-range bonuses (0 dmg).
    let (mut s, [ogre, e1, e_far]) = TestServer::arena([
        Seat::rad(HeroId::OGRE_MAGI)
            .level(30)
            .learn(Ab::MULTICAST, 3)
            .talent(TalentSlot::of::<6>())
            .items([
                ItemId::HEART,
                ItemId::HEART,
                ItemId::HEART,
                ItemId::HEART,
                ItemId::DAGON,
            ]),
        Seat::dire(HeroId::PUDGE).east(250).item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE).east(1350).item(ItemId::HEART),
    ])
    .passive()
    .build();

    // Control: without Aether Lens, e_far at 1350u (> 650 + 600 = 1250u) is out of range (0 dmg).
    let m_ctrl = s.checkpoint();
    s.hero(ogre).use_item_on("item_dagon", e1).until_cast();
    s.advance(1.2.s());
    s.observe_damage_since(m_ctrl, e1)
        .by_item("item_dagon")
        .assert_in(Interval::data(
            "Control: primary e1 hit by Dagon 1",
            275..=305,
        ));
    s.observe_damage_since(m_ctrl, e_far)
        .by_item("item_dagon")
        .assert_eq(0);

    // Probe: with Aether Lens (+200 -> 1450u > 1350u), item Multicast hits e_far at 1350u!
    s.hero(ogre)
        .item("item_aether_lens")
        .refresh_hero(true, true);
    s.advance(100.ms());
    let m_probe = s.checkpoint();
    s.hero(ogre).use_item_on("item_dagon", e1).until_cast();
    s.advance(1.2.s());
    s.observe_damage_since(m_probe, e1)
        .by_item("item_dagon")
        .assert_in(Interval::data(
            "Control: primary e1 hit by Dagon 1 with Lens",
            275..=305,
        ));
    s.observe_damage_since(m_probe, e_far)
        .by_item("item_dagon")
        .assert_in(Interval::data(
            "Probe: Aether Lens extends item Multicast search to e_far at 1350u",
            275..=305,
        ));
}

/// An Ogre Magi whose Multicast always casts exactly twice: rank 1 has no 3x or 4x, and 75% + 10%
/// (L25) + 1% for each 16 of his 282 Strength is past 100%.
fn twice_casting_ogre(skills: &[(Ab, u8)]) -> Seat {
    Seat::rad(HeroId::OGRE_MAGI)
        .level(30)
        .skills(skills)
        .learn(Ab::MULTICAST, 1)
        .talent(TalentSlot::of::<6>())
        .items([ItemId::HEART; 4])
        .passive()
}

fn sturdy(seat: Seat) -> Seat {
    seat.level(20).items([ItemId::HEART; 3]).passive()
}

/// The extra Bloodlust is on the second ally with the first, not 0.6 s after it.
#[test]
#[ignore = "pv3 RED: a multicast Bloodlust lands with the cast (live tick 0; dotaoss 0.6 s later)"]
fn multicast_bloodlust_reaches_the_second_ally_with_the_cast() {
    let (mut s, [ogre, ally]) = TestServer::arena([
        twice_casting_ogre(&[(Ab::BLOODLUST, 4)]),
        Seat::rad(HeroId::SVEN).east(250).passive(),
    ])
    .build();
    s.hero(ogre)
        .cast_on(Ab::BLOODLUST, ogre)
        .until_effect(ogre, Ef::BLOODLUST);
    s.advance(100.ms());
    s.observe(ally).has_effect(Ef::BLOODLUST).assert_true();
}

/// The first extra Bloodlust is always the Ogre's own, and begins anew on an Ogre who wears one.
#[test]
#[ignore = "pv3 RED: a multicast Bloodlust refreshes the Ogre's own (live every time of 9; dotaoss passes him over)"]
fn multicast_bloodlust_refreshes_ogre_magi_first() {
    let (mut s, [ogre, ally]) = TestServer::arena([
        twice_casting_ogre(&[(Ab::BLOODLUST, 4)]),
        Seat::rad(HeroId::SVEN).east(250).passive(),
    ])
    .build();
    s.hero(ogre)
        .cast_on(Ab::BLOODLUST, ally)
        .until_effect(ally, Ef::BLOODLUST);
    s.advance(20.s());
    // Control: the first cast's extra one is on the Ogre, with 10 of its 30 s left.
    s.observe(ogre).has_effect(Ef::BLOODLUST).assert_true();
    s.hero(ogre)
        .refresh_hero(true, true)
        .cast_on(Ab::BLOODLUST, ally)
        .until_cast();
    s.advance(15.s());
    s.observe(ally).has_effect(Ef::BLOODLUST).assert_true();
    s.observe(ogre).has_effect(Ef::BLOODLUST).assert_true();
}

/// Fire Shield multicasts as Bloodlust does, all of it on the tick of the cast.
#[test]
#[ignore = "pv3 RED: a multicast Fire Shield lands with the cast (live tick 0; dotaoss 0.6 s later)"]
fn multicast_fire_shield_reaches_the_second_ally_with_the_cast() {
    let (mut s, [ogre, ally]) = TestServer::arena([
        twice_casting_ogre(&[]).shard(),
        Seat::rad(HeroId::SVEN).east(250).passive(),
    ])
    .build();
    s.hero(ogre)
        .cast_on(Ab::FIRE_SHIELD, ally)
        .until_effect(ally, Ef::FIRE_SHIELD);
    s.advance(100.ms());
    s.observe(ogre).has_effect(Ef::FIRE_SHIELD).assert_true();
}

/// A multicast item strikes every target of it on the tick of the cast.
#[test]
#[ignore = "pv3 RED: a multicast Dagon strikes both enemies at once (live tick 0; dotaoss 0.6 s later)"]
fn multicast_dagon_strikes_the_second_enemy_with_the_first() {
    let (mut s, [ogre, first, second]) = TestServer::arena([
        twice_casting_ogre(&[]).item(ItemId::DAGON),
        sturdy(Seat::dire(HeroId::PUDGE).east(350)),
        sturdy(Seat::dire(HeroId::PUDGE).offset(350, 200)),
    ])
    .build();
    let mark = s.checkpoint();
    s.hero(ogre)
        .use_item_on(ItemId::DAGON, first)
        .until_damage_on(first);
    s.advance(100.ms());
    s.observe_damage_since(mark, second)
        .by_item(ItemId::DAGON)
        .assert_gt(0);
}

/// What was multicast is cast: the waves still to come outlive the Ogre.
#[test]
#[ignore = "pv3 RED: the second Fireblast lands though Ogre Magi has died (live every wave; dotaoss none)"]
fn multicast_fireblast_lands_after_ogre_magi_dies() {
    let (mut s, [ogre, foe]) = TestServer::arena([
        twice_casting_ogre(&[(Ab::FIREBLAST, 1)]),
        sturdy(Seat::dire(HeroId::PUDGE).east(350)),
    ])
    .build();
    let mark = s.checkpoint();
    s.hero(ogre)
        .cast_on(Ab::FIREBLAST, foe)
        .until_damage_on(foe);
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::FIREBLAST)
        .assert_eq(69);
    s.hero(ogre).suicide();
    s.advance(1.s());
    s.observe(ogre).alive.assert_false();
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::FIREBLAST)
        .assert_eq(138);
}

/// Each multicast of Ignite is a whole Ignite: at its target and at one more enemy.
#[test]
#[ignore = "pv3 RED: a doubled Ignite sets four enemies on fire (dotaoss three)"]
fn multicast_ignite_throws_at_two_enemies_each_time() {
    let (mut s, [ogre, a, b, c, d]) = TestServer::arena([
        twice_casting_ogre(&[(Ab::IGNITE, 1)]),
        sturdy(Seat::dire(HeroId::PUDGE).east(400)),
        sturdy(Seat::dire(HeroId::SVEN).offset(400, 300)),
        sturdy(Seat::dire(HeroId::AXE).offset(400, -300)),
        sturdy(Seat::dire(HeroId::LINA).offset(0, 500)),
    ])
    .build();
    s.hero(ogre).cast_on(Ab::IGNITE, a).until_cast();
    s.advance(1500.ms());
    for foe in [a, b, c, d] {
        s.observe(foe).has_effect(Ef::OGRE_IGNITE).assert_true();
    }
}
