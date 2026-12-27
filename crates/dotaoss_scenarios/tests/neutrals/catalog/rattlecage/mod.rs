//! Dota 7.42a (`build 7029`) parity tests for Rattlecage (`item_rattlecage`, T3 artifact).

use dotaoss_proto::{AbilityId as Ab, DamageKind, EffectId as Ef, HeroId, ItemId, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east, item};

mod legacy_non_vscript;

#[test]
fn rattlecage_threshold_reset_interval_radius_barrier_bkb_disjoint_and_hero_priority() {
    // Rattlecage (T3 artifact, passive):
    // - Accumulates incoming damage; at 220 damage fires up to `target_count = 2` 1000 u/s
    //   projectiles within `radius = 600`, prioritizing heroes over creeps.
    // - Each bolt deals `110` Physical damage (`by_item("item_rattlecage")`) and slows MS+AS by `100`
    //   for `0.2s` (`modifier_item_rattlecage_slow`).
    // - Damage counter resets after `7.0s` without taking damage.
    // - Barrier-absorbed damage (Pipe) does NOT trigger; skips BKB enemies; disjointable by Blink.
    let (mut s, [abaddon, bane, foe1, foe2, foe3]) = TestServer::arena([
        Seat::rad(HeroId::ABADDON)
            .level(1)
            .items([ItemId::HEART; 2])
            .neutral(
                3,
                "item_rattlecage",
                Some(item("item_enhancement_mystical")),
            ),
        Seat::dire(HeroId::BANE)
            .level(12)
            .east(750) // Outside 600u Rattlecage radius; inside 850u Aether Lens range!
            .skills(&[(Ab::BRAIN_SAP, 2)]) // L2 Brain Sap = 160 Pure!
            .item("item_aether_lens")
            .item("item_dagon_3"), // Dagon 3 = 600 Magical (~376 w/o Pipe, ~277 w/ Pipe < 425 barrier)!
        Seat::dire(HeroId::LION)
            .level(18)
            .east(400) // 400u: inside 600u bare radius (0.40s bolt flight).
            .item(ItemId::HEART)
            .item("item_blink")
            .item("item_black_king_bar"),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(625) // 625u: outside 600u bare radius!
            .item(ItemId::HEART),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(1400) // Brought in later for hero-priority over creeps check.
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    s.advance(3500.ms()); // Clear live Blink Dagger 3.0s game-start lockout.

    // 1. Below 220 threshold (Bane L2 Brain Sap = 160 Pure): does NOT fire!
    let m0 = s.checkpoint();
    s.hero(bane).cast_on(Ab::BRAIN_SAP, abaddon).until_cast();
    s.advance(700.ms());
    s.observe_damage_since(m0, foe1)
        .by_item("item_rattlecage")
        .assert_eq(0);

    // 2. 7.0s damage_reset_interval: wait 7.5s, cast 160 Pure again -> STILL below 220 (no proc)!
    s.advance(7500.ms());
    s.hero(bane).refresh_hero(true, true);
    let m_reset = s.checkpoint();
    s.hero(bane).cast_on(Ab::BRAIN_SAP, abaddon).until_cast();
    s.advance(700.ms());
    s.observe_damage_since(m_reset, foe1)
        .by_item("item_rattlecage")
        .assert_eq(0);

    // 3. Within 7.0s window: wait 2.0s, cast 160 Pure again (160 + 160 = 320 >= 220) -> TRIGGERS!
    //    - `foe1` L18 Lion (~7.82 armor -> 0.6807): 110 * 0.6807 = 74.9 (73..=77 Physical) + slow!
    //    - `foe2` at 625u (> 600u bare radius) takes 0!
    s.advance(2.s());
    s.hero(bane).refresh_hero(true, true);
    let m1 = s.checkpoint();
    s.hero(bane).cast_on(Ab::BRAIN_SAP, abaddon).until_cast();
    s.advance(460.ms()); // Mid-beat inside 0.20s slow window after 0.40s bolt arrival!
    s.observe_damage_since(m1, foe1)
        .by_item("item_rattlecage")
        .assert_in(Interval::data(
            "Rattlecage bolt deals 110 Physical on L18 Lion (~7.8 armor -> 74.9)",
            73..=77,
        ));
    s.observe(foe1)
        .has_effect(Ef::RATTLECAGE_SLOW)
        .assert_true();
    s.observe_damage_since(m1, foe2)
        .by_item("item_rattlecage")
        .assert_eq(0);
    s.advance(400.ms()); // Past 0.2s slow expiry.
    s.observe(foe1)
        .has_effect(Ef::RATTLECAGE_SLOW)
        .assert_false();

    // 4. Pipe barrier absorbing Dagon 3 (~277 Magical -> 0 HP lost): does NOT trigger Rattlecage!
    s.advance(7500.ms());
    s.hero(bane).refresh_hero(true, true);
    s.hero(abaddon).item("item_pipe").refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(abaddon).use_item("item_pipe");
    s.advance(100.ms());
    let m_bar = s.checkpoint();
    s.hero(bane)
        .use_item_on("item_dagon_3", abaddon)
        .until_cast();
    s.advance(800.ms());
    s.observe_damage_since(m_bar, foe1)
        .by_item("item_rattlecage")
        .assert_eq(0);

    // 5. BKB skips BKB'd enemy `foe1`: move foe2 away, pop BKB on foe1, trigger Dagon 3!
    s.hero(foe2).at(arena_east(1200));
    s.advance(9.s()); // Clear Pipe barrier & reset Rattlecage counter.
    s.hero(bane).refresh_hero(true, true);
    s.hero(foe1).use_item("item_black_king_bar");
    s.advance(100.ms());
    let m_bkb = s.checkpoint();
    s.hero(bane)
        .use_item_on("item_dagon_3", abaddon)
        .until_cast();
    s.advance(800.ms());
    s.observe_damage_since(m_bkb, foe1)
        .by_item("item_rattlecage")
        .assert_eq(0);

    // 6. Blink disjoint: wait BKB expiry, move foe1 to 550u (0.55s flight), trigger, blink at +150ms!
    s.advance(9500.ms());
    s.hero(bane).refresh_hero(true, true);
    s.hero(foe1).at(arena_east(550));
    s.advance(100.ms());
    let m_disj = s.checkpoint();
    s.hero(bane)
        .use_item_on("item_dagon_3", abaddon)
        .until_cast();
    s.advance(150.ms());
    s.hero(foe1).use_item_on("item_blink", arena_east(950));
    s.advance(700.ms());
    s.observe_damage_since(m_disj, foe1)
        .by_item("item_rattlecage")
        .assert_eq(0);

    // 7. Hero priority over creeps (`target_count: 2` with 1 hero `foe3` + 2 Dire lane creeps):
    //    `foe3` MUST always be struck!
    s.advance(7500.ms());
    s.hero(bane).refresh_hero(true, true);
    s.hero(foe3).at(arena_east(400));
    let c1 = s.spawn_demo_melee_creep(abaddon, Team::Dire, arena_east(150));
    let c2 = s.spawn_demo_melee_creep(abaddon, Team::Dire, arena_east(280));
    let _ = (c1, c2);
    s.advance(100.ms());
    let m_prio = s.checkpoint();
    s.hero(bane)
        .use_item_on("item_dagon_3", abaddon)
        .until_cast();
    s.advance(700.ms());
    s.observe_damage_since(m_prio, foe3)
        .by_item("item_rattlecage")
        .assert_in(Interval::data(
            "Rattlecage prioritizes enemy hero over 2 closer lane creeps (110/1.18 = 93.2)",
            92..=94,
        ));
}

#[test]
fn rattlecage_aoe_increase_with_chasm_stone_at_spawn() {
    // Test Chasm Stone (+40 AoE -> 640u) equipped at spawn hitting foe at 625u!
    let (mut s, [abaddon, bane, foe]) = TestServer::arena([
        Seat::rad(HeroId::ABADDON)
            .level(1)
            .items([ItemId::HEART; 2])
            .item("item_chasm_stone")
            .neutral(
                3,
                "item_rattlecage",
                Some(item("item_enhancement_mystical")),
            ),
        Seat::dire(HeroId::BANE)
            .level(12)
            .east(750)
            .item("item_aether_lens")
            .item("item_dagon_3"),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(625)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    let m = s.checkpoint();
    s.hero(bane)
        .use_item_on("item_dagon_3", abaddon)
        .until_cast();
    s.advance(800.ms());
    s.observe_damage_since(m, foe)
        .by_item("item_rattlecage")
        .assert_in(Interval::data(
            "Chasm Stone (+40 AoE) widens Rattlecage 600 -> 640u hitting 625u foe (93.2)",
            92..=94,
        ));
}

#[test]
fn rattlecage_single_large_hit_fires_only_one_burst() {
    // Verified on live Dota 7.42a (`build 7029`): a single L3 Finger of Death (~494 post-MR >= 2*220)
    // fires only 1 Rattlecage bolt (~75 Physical on L18 Lion), NOT 2 bursts (~150)!
    // Control (same trigger, equal in both engines): one 300 Pure enemy hit (220 <= 300 < 440)
    // fires exactly 1 bolt (75); the 7s accumulator reset then passes before the subject hit.
    let (mut s, [abaddon, lion]) = TestServer::arena([
        Seat::rad(HeroId::ABADDON)
            .level(1)
            .items([ItemId::HEART; 2])
            .neutral(
                3,
                "item_rattlecage",
                Some(item("item_enhancement_mystical")),
            ),
        Seat::dire(HeroId::LION)
            .level(18)
            .east(400)
            .skills(&[(Ab::FINGER_OF_DEATH, 3)])
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    let m_ctrl = s.checkpoint();
    s.hero(lion).hit(abaddon, 300, DamageKind::Pure);
    s.advance(800.ms());
    s.observe_damage_since(m_ctrl, lion)
        .by_item("item_rattlecage")
        .assert_eq(75);
    s.advance(8.s());

    let m = s.checkpoint();
    s.hero(lion)
        .cast_on(Ab::FINGER_OF_DEATH, abaddon)
        .until_cast();
    s.advance(1100.ms());
    s.observe_damage_since(m, lion)
        .by_item("item_rattlecage")
        .assert_in(Interval::data(
            "Single >=440 dmg hit fires only 1 Rattlecage bolt (~75), not 2 (~150)",
            73..=77,
        ));
}

#[test]
fn rattlecage_self_damage_accumulates_toward_threshold() {
    // Verified on live Dota 7.42a (`build 7029`): 160 Pure (Bane Brain Sap L2) + 2x 38 Pure self-damage
    // (Abaddon Mist Coil L1) = 236 >= 220 triggers Rattlecage (firing 1 bolt = ~75 Physical on L18 Lion)!
    // Controls (equal in both engines): Brain Sap's 160 alone fires nothing; topping it up with 76
    // Pure from Bane (enemy-sourced) fires 1 bolt (75). The 7s accumulator reset then passes.
    let (mut s, [abaddon, bane, lion]) = TestServer::arena([
        Seat::rad(HeroId::ABADDON)
            .level(1)
            .items([ItemId::HEART; 2])
            .skills(&[(Ab::MIST_COIL, 1)])
            .neutral(
                3,
                "item_rattlecage",
                Some(item("item_enhancement_mystical")),
            ),
        Seat::dire(HeroId::BANE)
            .level(12)
            .east(750)
            .skills(&[(Ab::BRAIN_SAP, 2)])
            .item("item_aether_lens"),
        Seat::dire(HeroId::LION)
            .level(18)
            .east(400)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    let m_ctrl = s.checkpoint();
    s.hero(bane).cast_on(Ab::BRAIN_SAP, abaddon).until_cast(); // 160 Pure (< 220)
    s.advance(300.ms());
    s.observe_damage_since(m_ctrl, lion)
        .by_item("item_rattlecage")
        .assert_eq(0);
    s.hero(bane).hit(abaddon, 76, DamageKind::Pure); // 236 >= 220 from enemies
    s.advance(800.ms());
    s.observe_damage_since(m_ctrl, lion)
        .by_item("item_rattlecage")
        .assert_eq(75);
    s.advance(8.s());

    s.hero(bane).refresh_hero(true, true);
    s.hero(bane).cast_on(Ab::BRAIN_SAP, abaddon).until_cast(); // 160 Pure (< 220)
    let m = s.checkpoint();
    s.hero(abaddon).cast_on(Ab::MIST_COIL, lion).until_cast(); // +38 self (198)
    s.hero(abaddon).refresh_hero(true, true);
    s.hero(abaddon).cast_on(Ab::MIST_COIL, lion).until_cast(); // +38 self (236 >= 220 -> triggers!)
    s.advance(800.ms());
    s.observe_damage_since(m, lion)
        .by_item("item_rattlecage")
        .assert_in(Interval::data(
            "Self-damage pushes 160 -> 236 >= 220 and triggers Rattlecage bolt (~75)",
            73..=77,
        ));
}

/// Rattlecage ignores HP Removal (Soul Ring self-sacrifice), enforcing the standard HP-Removal
/// contract; live Dota 7029 omits the HPLOSS check on Rattlecage and procs a bolt on 2x Soul Ring.
#[test]
fn rattlecage_ignores_hp_removal_from_soul_ring() {
    let (mut s, [abaddon, lion]) = TestServer::arena([
        Seat::rad(HeroId::ABADDON)
            .level(1)
            .items([ItemId::HEART, ItemId::HEART])
            .item("item_soul_ring")
            .neutral(
                3,
                "item_rattlecage",
                Some(item("item_enhancement_mystical")),
            ),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(350)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Control: 300 Pure enemy hit triggers 1 Rattlecage bolt (110 / 1.18 = 93.2 on L1 Lion).
    let m_ctrl = s.checkpoint();
    s.hero(lion).hit(abaddon, 300, DamageKind::Pure);
    s.advance(800.ms());
    s.observe_damage_since(m_ctrl, lion)
        .by_item("item_rattlecage")
        .assert_in(Interval::data(
            "control: 300 Pure triggers 1 bolt (110 / 1.18 = 93.2)",
            92..=94,
        ));
    s.advance(7.5.s());

    // Subject: two Soul Ring sacrifices (HP Removal) do not trigger a Rattlecage bolt.
    let m_sr = s.checkpoint();
    s.hero(abaddon).use_item("item_soul_ring").until_cast();
    s.hero(abaddon).refresh_hero(true, false);
    s.hero(abaddon).use_item("item_soul_ring").until_cast();
    s.advance(800.ms());
    s.observe_damage_since(m_sr, lion)
        .by_item("item_rattlecage")
        .expect_dota_bug(
            "dota-742a-7029-rattlecage-triggers-on-hp-removal",
            "Rattlecage ignores HP Removal from Soul Ring (live 7029 forgets DOTA_DAMAGE_FLAG_HPLOSS check)",
        )
        .assert_eq(0);
}

#[test]
fn rattlecage_does_not_trigger_on_manta_illusion_damage() {
    let (mut s, [abaddon, lion]) = TestServer::arena([
        Seat::rad(HeroId::ABADDON)
            .level(10)
            .items([ItemId::HEART, ItemId::HEART, ItemId::MANTA])
            .neutral(
                3,
                "item_rattlecage",
                Some(item("item_enhancement_mystical")),
            ),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(350)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Control: the real Abaddon taking 300 Pure triggers 1 Rattlecage bolt (~93 Physical on Lion).
    let m_ctrl = s.checkpoint();
    s.hero(lion).hit(abaddon, 300, DamageKind::Pure);
    s.advance(800.ms());
    s.observe_damage_since(m_ctrl, lion)
        .by_item("item_rattlecage")
        .assert_in(Interval::data(
            "control: real Abaddon triggers 1 bolt (110 / 1.18 = 93.2)",
            92..=94,
        ));

    // A Manta illusion of Abaddon taking 300% of 120 = 360 >= 220 does NOT fire Rattlecage.
    s.hero(abaddon).use_item(ItemId::MANTA).until_cast();
    s.advance(250.ms());
    let ill0 = s.illusion(abaddon, 0);
    let ill1 = s.illusion(abaddon, 1);
    s.hero(abaddon).at(arena_east(1200)).hold();
    s.unit(ill1).at(arena_east(1350)).hold();
    s.advance(100.ms());
    s.unit(ill0).at(arena_east(100)).hold();
    s.advance(100.ms());
    let m_ill = s.checkpoint();
    s.hero(lion).hit(ill0, 120, DamageKind::Pure);
    s.advance(800.ms());
    s.observe_damage_since(m_ill, lion)
        .by_item("item_rattlecage")
        .assert_eq(0);
}
