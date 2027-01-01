//! Fatal Bonds (Q) and Shadow Word (W, incl. `unwired.txt` `tick_interval` audit) tests for Warlock.

use dotaoss_proto::{AbilityId as Ab, DamageKind, EffectId as Ef, HeroId, ItemId, TalentSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset,
};

use super::fx;

#[test]
fn warlock_fatal_bonds_rank_sweep_l10r_dispel_sr_linkens_lotus_gleipnir_bkb_and_non_recursive() {
    // Fatal Bonds (Q): mana 120/130/140/150, CD 42/34/26/18s, range 1000, duration 18s (S&Y 16% SR -> 15.12s),
    // search_aoe 700 (+60 Gleipnir = 760), share 15/18/21/24% (+4% L10R `TalentSlot::of::<1>()` = 28%) of pre-mitigation dmg
    // with SAME DamageKind, non-recursive, Basic-dispellable (Lotus), Linken's block, Lotus reflect.
    // Allied Ogre Fireblast R4 = 250 Magical on foe1 (L1 Sven 0.73x -> 182.5 dmg on foe1):
    //   Shared pre-mitigation Magical to foe2 (L1 Sven 0.73x):
    //   R1 (15%): 250 * 0.15 * 0.73 = 27.4 | R4 (24%): 250 * 0.24 * 0.73 = 43.8 | R4+L10R (28%): 250 * 0.28 * 0.73 = 51.1!
    let (mut s, [warlock, ogre, foe1, foe2, edge_foe]) = TestServer::arena([
        Seat::rad(HeroId::WARLOCK)
            .level(15)
            .skills(&[(Ab::FATAL_BONDS, 1)]),
        Seat::rad(HeroId::OGRE_MAGI)
            .level(7)
            .offset(0, -240)
            .skills(&[(Ab::FIREBLAST, 4)]),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(350)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .item(ItemId::LINKENS_SPHERE)
            .item(ItemId::LOTUS_ORB),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .offset(350, 200)
            .item(ItemId::HEART)
            .item("item_black_king_bar"),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(1100)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // 1. Linken's Sphere blocks Fatal Bonds on primary target (neither foe1 nor foe2 bonded)!
    s.hero(warlock).cast_on(Ab::FATAL_BONDS, foe1).until_cast();
    s.observe(foe1).has_effect(Ef::FATAL_BONDS).assert_false();
    s.observe(foe2).has_effect(Ef::FATAL_BONDS).assert_false();
    s.observe(foe1)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_eq(14.s());
    s.hero(foe1)
        .drop_item(ItemId::LINKENS_SPHERE, arena_east(350));
    s.advance(100.ms());

    // 2. Rank sweep R1 & R4: mana 120/150, CD 42/18s, shared dmg 27.4 / 43.8, non-recursive on foe1,
    //    and edge_foe at 1100 (750u from foe1 > 700u search_aoe + 48u hull) is NOT bonded!
    s.hero(warlock).refresh_hero(true, true);
    s.set_mana(warlock, 300);
    s.hero(warlock).cast_on(Ab::FATAL_BONDS, foe1).until_cast();
    s.observe(warlock).mana.assert_in(Interval::data(
        "R1 Fatal Bonds mana = 120 (300 -> 180)",
        178..=185,
    ));
    s.observe(warlock)
        .ability(Ab::FATAL_BONDS)
        .cooldown
        .assert_in(Interval::data(
            "R1 Fatal Bonds CD = 42s",
            41750.ms()..=42050.ms(),
        ));
    s.observe(foe1).has_effect(Ef::FATAL_BONDS).assert_true();
    s.observe(foe2).has_effect(Ef::FATAL_BONDS).assert_true();
    s.observe(edge_foe)
        .has_effect(Ef::FATAL_BONDS)
        .assert_false();
    let m1 = s.checkpoint();
    s.hero(ogre).cast_on(Ab::FIREBLAST, foe1).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m1, foe1)
        .by_ability(Ab::FATAL_BONDS)
        .assert_eq(0);
    s.observe_damage_since(m1, foe2)
        .by_ability(Ab::FATAL_BONDS)
        .assert_in(Interval::data(
            "R1 Fatal Bonds 15% of 250 Magical on Sven (0.73x) = 27.4",
            28..=28,
        ));

    // Wait out Ogre's 1.5s Fireblast stun, then Basic dispel (Lotus self-cast) removes Fatal Bonds from foe1!
    s.advance(1.6.s());
    s.hero(foe1)
        .use_item_on(ItemId::LOTUS_ORB, foe1)
        .until_cast();
    s.observe(foe1).has_effect(Ef::FATAL_BONDS).assert_false();

    // 3. R4 + L10R (`TalentSlot::of::<1>()` +4% -> 28%) + Gleipnir (+60 -> 760u bonds edge_foe at 750u!) + Lotus reflect!
    s.advance(18.5.s());
    s.hero(warlock)
        .learn(Ab::FATAL_BONDS, 3)
        .talent(TalentSlot::of::<1>())
        .item("item_gungir")
        .refresh_hero(true, true);
    s.hero(ogre).refresh_hero(true, true);
    s.hero(foe1).refresh_hero(true, true);
    s.hero(foe1)
        .use_item_on(ItemId::LOTUS_ORB, foe1)
        .until_cast();
    s.set_mana(warlock, 300);
    s.hero(warlock).cast_on(Ab::FATAL_BONDS, foe1).until_cast();
    s.observe(warlock).mana.assert_in(Interval::data(
        "R4 Fatal Bonds mana = 150 (300 -> 150)",
        148..=155,
    ));
    s.observe(warlock)
        .ability(Ab::FATAL_BONDS)
        .cooldown
        .assert_in(Interval::data(
            "R4 Fatal Bonds CD = 18s",
            17750.ms()..=18050.ms(),
        ));
    // Lotus reflected Fatal Bonds back onto Warlock & Ogre!
    s.observe(warlock).has_effect(Ef::FATAL_BONDS).assert_true();
    // Gleipnir +60 search_aoe (760u) bonded edge_foe at 730u from foe1!
    s.observe(edge_foe)
        .has_effect(Ef::FATAL_BONDS)
        .assert_true();
    let m4 = s.checkpoint();
    s.hero(ogre).cast_on(Ab::FIREBLAST, foe1).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m4, foe2)
        .by_ability(Ab::FATAL_BONDS)
        .assert_in(Interval::data(
            "R4 + L10R 28% of 250 Magical on Sven (0.73x) = 51.1",
            48..=54,
        ));
    s.observe_damage_since(m4, edge_foe)
        .by_ability(Ab::FATAL_BONDS)
        .assert_in(Interval::data(
            "Gleipnir bonded edge_foe also takes 51.1",
            48..=54,
        ));

    // 4. BKB suppresses Fatal Bonds shared damage onto foe2! (Wait out Lotus-reflected Fireblast stun on Ogre.)
    s.advance(1.6.s());
    s.hero(ogre).refresh_hero(true, true);
    s.hero(foe2).use_item("item_black_king_bar").until_cast();
    let mb = s.checkpoint();
    s.hero(ogre).cast_on(Ab::FIREBLAST, foe1).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(mb, foe2)
        .by_ability(Ab::FATAL_BONDS)
        .assert_eq(0);
    let _ = ARENA_WEST;
}

#[test]
fn warlock_shadow_word_rank_sweep_timeline_aoe_gleipnir_l10l_l15l_kaya_dispel_linkens_lotus_bkb() {
    // Shadow Word (W): mana 110/120/130/140, CD 15/14/13/12s, duration 10s, tick_interval 0.5s (`unwired.txt` #5),
    // DPS 15/25/35/45 (+15 L15L `TalentSlot::of::<2>()` = 60 -> 30 per 0.5s tick),
    // spell_aoe 250 (+60 Gleipnir = 310), L10L (`TalentSlot::of::<0>()` +8% primary ally MS / -8% primary enemy MS),
    // Basic-dispellable (Lotus), Linken's block, Lotus reflect, Kaya +6%, BKB takes reduced AoE DoT without slow!
    let (mut s, [warlock, ally, foe, near_foe]) = TestServer::arena([
        Seat::rad(HeroId::WARLOCK)
            .level(15)
            .skills(&[(Ab::SHADOW_WORD, 1)]),
        Seat::rad(HeroId::SVEN).level(1).offset(350, -150),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(350)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .item(ItemId::LINKENS_SPHERE)
            .item(ItemId::LOTUS_ORB)
            .item("item_black_king_bar"),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(630)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // 1. Linken's Sphere blocks Shadow Word on enemy!
    s.hero(warlock).cast_on(Ab::SHADOW_WORD, foe).until_cast();
    s.observe(foe).has_effect(Ef::SHADOW_WORD).assert_false();
    s.observe(foe)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_eq(14.s());
    s.hero(foe)
        .drop_item(ItemId::LINKENS_SPHERE, arena_east(350));
    s.advance(100.ms());

    // 2. R1 Enemy Shadow Word (15 DPS, 0.5s tick_interval -> 7.5 raw / 5.5 post-MR per 0.5s tick):
    //    Timeline check: 0 dmg at +0.2s, >=1 tick by +0.7s, ~3 ticks by +1.7s (~16 dmg on L1 Sven)!
    //    Also simultaneously heals ally at offset(350,-150) (150u < 250u AoE), while missing near_foe at east(630) (280u > 250u)!
    s.hero(warlock).refresh_hero(true, true);
    s.set_mana(warlock, 300);
    s.set_hp(ally, 300);
    let m1 = s.checkpoint();
    s.hero(warlock).cast_on(Ab::SHADOW_WORD, foe).until_cast();
    s.observe(warlock).mana.assert_in(Interval::data(
        "R1 Shadow Word mana = 110 (300 -> 190)",
        188..=195,
    ));
    s.observe(warlock)
        .ability(Ab::SHADOW_WORD)
        .cooldown
        .assert_in(Interval::data(
            "R1 Shadow Word CD = 15s",
            14750.ms()..=15050.ms(),
        ));
    s.advance(200.ms());
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::SHADOW_WORD)
        .assert_eq(0);
    s.advance(500.ms());
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::SHADOW_WORD)
        .assert_in(Interval::data(
            "R1 Shadow Word 1st 0.5s tick (~5.5 dmg)",
            4..=8,
        ));
    s.advance(1.0.s());
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::SHADOW_WORD)
        .assert_in(Interval::data(
            "R1 Shadow Word 3 ticks over 1.7s (~16.4 dmg)",
            14..=20,
        ));
    s.observe_damage_since(m1, near_foe)
        .by_ability(Ab::SHADOW_WORD)
        .assert_eq(0);
    // Ally at 150u from foe was healed by 3 ticks (22.5 HP + ~4 base regen -> ~326 HP)!
    s.observe(ally).hp.assert_in(Interval::data(
        "R1 Shadow Word AoE heals ally ~22.5 + ~4 regen (300 -> ~326)",
        318..=335,
    ));

    // Basic dispel (Lotus self-cast) removes Shadow Word from foe!
    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();
    s.observe(foe).has_effect(Ef::SHADOW_WORD).assert_false();

    // Wait out R1 Shadow Word 10s duration so ally has no stale R1 buff before L10L + R4 cast!
    s.advance(8.5.s());
    s.hero(foe).refresh_hero(true, true);
    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();

    // 3. R4 + L10L (+8% ally MS / -8% enemy MS: Sven 325 -> 351 / 299) + L15L (+15 -> 60 DPS)
    //    + Kaya (+6% -> 60 * 0.7738 = 46.4 DPS -> ~93 over 2.2s) + Gleipnir (+60 -> 310u hits near_foe at 280u!)
    //    + Lotus reflects Shadow Word onto Warlock!
    s.hero(warlock)
        .learn(Ab::SHADOW_WORD, 3)
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<2>())
        .item("item_kaya")
        .item("item_gungir")
        .refresh_hero(true, true);
    s.set_mana(warlock, 300);
    let m4 = s.checkpoint();
    s.hero(warlock).cast_on(Ab::SHADOW_WORD, foe).until_cast();
    s.observe(warlock).mana.assert_in(Interval::data(
        "R4 Shadow Word mana = 140 (300 -> 160)",
        158..=165,
    ));
    s.observe(warlock)
        .ability(Ab::SHADOW_WORD)
        .cooldown
        .assert_in(Interval::data(
            "R4 Shadow Word CD = 12s",
            11750.ms()..=12050.ms(),
        ));
    s.advance(700.ms());
    // L10L slows primary enemy target Sven -8% (325 -> 299)!
    s.observe(foe).move_speed.assert_in(Interval::data(
        "L10L Shadow Word slows enemy Sven -8% (325 -> 299)",
        fx(297)..=fx(301),
    ));
    s.advance(1.5.s());
    s.observe_damage_since(m4, foe)
        .by_ability(Ab::SHADOW_WORD)
        .assert_in(Interval::data(
            "R4 + L15L + Kaya 4 ticks over 2.2s (~93 dmg)",
            96..=96,
        ));
    s.observe_damage_since(m4, near_foe)
        .by_ability(Ab::SHADOW_WORD)
        .assert_in(Interval::data(
            "Gleipnir +60 AoE (310u) hits near_foe at 280u (~93 dmg)",
            96..=96,
        ));
    // Lotus reflected Shadow Word onto Warlock too!
    s.observe_damage_since(m4, warlock)
        .by_ability(Ab::SHADOW_WORD)
        .assert_in(Interval::data(
            "4 reflected beats, the Kaya left out: 4 * 19",
            76..=76,
        ));

    // 4. Direct ally cast with L10L speeds ally (+8% -> 351); BKB enemy in AoE takes reduced DoT, no slow!
    s.advance(8.5.s());
    s.hero(warlock).refresh_hero(true, true);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let mb = s.checkpoint();
    s.hero(warlock).cast_on(Ab::SHADOW_WORD, ally).until_cast();
    s.advance(700.ms());
    s.observe(ally).move_speed.assert_in(Interval::data(
        "Direct ally cast L10L Shadow Word speeds ally +8% (325 -> 351)",
        fx(349)..=fx(353),
    ));
    s.advance(1.5.s());
    s.observe(foe).move_speed.assert_eq(fx(325));
    s.observe_damage_since(mb, foe)
        .by_ability(Ab::SHADOW_WORD)
        .assert_in(Interval::data(
            "Shadow Word AoE DoT vs BKB over 2.2s (~37 dmg)",
            40..=40,
        ));
}

#[test]
fn warlock_fatal_bonds_chains_from_secondary_targets() {
    // Live Dota 7.42a (`7029`): Fatal Bonds chains outward from already-bonded enemies (`search_aoe = 700`),
    // reaching `chained_foe` at east(1200) (800u > 700u from `foe1` at east(400), 550u < 700u from `foe2` at east(650)),
    // while `solo_far` at east(-360) (760u from `foe1`, 1010u from `foe2`) is NOT bonded (negative control).
    // `dotaoss` (`cast_fatal_bonds`) only queries a single static 700u circle around `foe1`, missing `chained_foe`.
    let (mut s, [warlock, foe1, foe2, chained_foe, solo_far]) = TestServer::arena([
        Seat::rad(HeroId::WARLOCK)
            .level(7)
            .skills(&[(Ab::FATAL_BONDS, 4)]),
        Seat::dire(HeroId::SVEN).level(1).east(400),
        Seat::dire(HeroId::SVEN).level(1).east(650),
        Seat::dire(HeroId::SVEN).level(1).east(1200),
        Seat::dire(HeroId::SVEN).level(1).east(-360),
    ])
    .passive()
    .build();

    s.hero(warlock).cast_on(Ab::FATAL_BONDS, foe1).until_cast();
    // Controls (pass in both engines): primary & nearby enemy bonded; isolated distant enemy not bonded.
    s.observe(foe1).has_effect(Ef::FATAL_BONDS).assert_true();
    s.observe(foe2).has_effect(Ef::FATAL_BONDS).assert_true();
    s.observe(solo_far)
        .has_effect(Ef::FATAL_BONDS)
        .assert_false();
    // Chained enemy 800u from foe1, 550u from foe2: true in Dota 7029, false in dotaoss!
    s.observe(chained_foe)
        .has_effect(Ef::FATAL_BONDS)
        .assert_true();
}

#[test]
fn warlock_shadow_word_l10l_aoe_secondary_units_do_not_get_ms_modifier() {
    // Live Dota 7.42a (`7029`): Shadow Word's L10L (`+8%` ally MS / `-8%` enemy MS) applies ONLY to the primary
    // target carrying `modifier_warlock_shadow_word`; secondary allies/enemies inside the 250u AoE receive periodic
    // heal/damage without the L10L movement speed buff/slow!
    // `dotaoss` (`pulse_shadow_word`) applies a `SHADOW_WORD` stat modifier to every unit in the 250u AoE.
    let (mut s, [warlock, ally, foe, near_foe]) = TestServer::arena([
        Seat::rad(HeroId::WARLOCK)
            .level(10)
            .skills(&[(Ab::SHADOW_WORD, 4)])
            .talent(TalentSlot::of::<0>()),
        Seat::rad(HeroId::SVEN).level(1).offset(350, -150),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(350)
            .item(ItemId::HEART),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .offset(350, 150)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    let m = s.checkpoint();
    s.hero(warlock).cast_on(Ab::SHADOW_WORD, foe).until_cast();
    s.advance(700.ms());
    // Controls (pass in both engines): primary foe slowed -8% (325 -> 299), near_foe takes AoE Shadow Word DoT!
    s.observe(foe).move_speed.assert_in(Interval::data(
        "Primary enemy slowed -8% (325 -> 299)",
        fx(297)..=fx(301),
    ));
    s.observe_damage_since(m, near_foe)
        .by_ability(Ab::SHADOW_WORD)
        .assert_in(Interval::data("one beat", 17..=17));
    // Secondary units inside 250u AoE: Dota 7029 keeps ally & near_foe at 325 MS; dotaoss modifies them to 351 / 299!
    s.observe(ally).move_speed.assert_eq(fx(325));
    s.observe(near_foe).move_speed.assert_eq(fx(325));
}

#[test]
fn warlock_shadow_word_cast_again_on_its_victim_runs_beside_the_first() {
    let (mut s, [warlock, axe]) = TestServer::arena([
        Seat::rad(HeroId::WARLOCK)
            .level(12)
            .learn(Ab::SHADOW_WORD, 4)
            .item("item_refresher"),
        Seat::dire(HeroId::AXE)
            .east(400)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .facing_each_other()
    .build();
    s.advance(100.ms());
    let first = s.checkpoint();
    s.hero(warlock).cast_on(Ab::SHADOW_WORD, axe).until_cast();
    s.advance(2.2.s());
    // Control: the first one alone.
    s.observe_damage_since(first, axe)
        .by_ability(Ab::SHADOW_WORD)
        .assert_in(Interval::data("four beats of 17", 68..=68));
    s.hero(warlock)
        .use_item("item_refresher")
        .until_cast()
        .cast_on(Ab::SHADOW_WORD, axe)
        .until_cast();
    let second = s.checkpoint();
    s.advance(2.2.s());
    s.observe_damage_since(second, axe)
        .by_ability(Ab::SHADOW_WORD)
        .assert_in(Interval::data("eight or nine beats of 17", 136..=153));
}

#[test]
fn warlock_fatal_bonds_cast_twice_stacks_independently() {
    // Positive control: one R4 Fatal Bonds shares 24% of 200 Pure damage -> 48 on Sven.
    // Failing contract: casting Fatal Bonds a second time via Refresher Orb stacks a second
    // independent bond on live Dota 7029 -> 200 Pure on Axe shares 96 (2 * 24%) to Sven,
    // whereas dotaoss replaces the first bond and shares only 48.
    let (mut s, [warlock, axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::WARLOCK)
            .level(10)
            .learn(Ab::FATAL_BONDS, 4)
            .item("item_refresher"),
        Seat::dire(HeroId::AXE)
            .east(350)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
        Seat::dire(HeroId::SVEN)
            .east(550)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    s.hero(warlock).cast_on(Ab::FATAL_BONDS, axe).until_cast();
    // Control: single bond shares 24% of 200 Pure = 48.
    let m1 = s.checkpoint();
    s.hero(warlock)
        .damage_on(axe, 200, dotaoss_proto::DamageKind::Pure);
    s.advance(100.ms());
    s.observe_damage_since(m1, sven)
        .by_ability(Ab::FATAL_BONDS)
        .assert_eq(48);

    // Refresh and cast Fatal Bonds a second time -> two independent bonds share 2 * 48 = 96!
    s.hero(warlock)
        .use_item("item_refresher")
        .until_cast()
        .cast_on(Ab::FATAL_BONDS, axe)
        .until_cast();
    let m2 = s.checkpoint();
    s.hero(warlock)
        .damage_on(axe, 200, dotaoss_proto::DamageKind::Pure);
    s.advance(100.ms());
    s.observe_damage_since(m2, sven)
        .by_ability(Ab::FATAL_BONDS)
        .assert_eq(96);
}

#[test]
#[ignore = "pv3 RED: damage a barrier takes is not shared"]
fn fatal_bonds_share_the_damage_a_barrier_takes_for_its_bearer() {
    let (mut s, [warlock, shielded, bonded]) = TestServer::arena([
        Seat::rad(HeroId::WARLOCK)
            .level(7)
            .learn(Ab::FATAL_BONDS, 4),
        Seat::dire(HeroId::AXE)
            .east(400)
            .item(ItemId::HEART)
            .item("item_pipe"),
        Seat::dire(HeroId::SVEN)
            .offset(400, 300)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(warlock)
        .cast_on(Ab::FATAL_BONDS, shielded)
        .until_effect(bonded, Ef::FATAL_BONDS);
    // Out of the Pipe's reach while it is used.
    s.hero(bonded).at(arena_offset(400, 1900)).hold();
    s.hero(shielded).use_item("item_pipe").until_cast();
    s.hero(bonded).at(arena_offset(400, 300)).hold();
    s.advance(100.ms());
    let struck = s.checkpoint();
    s.hit(warlock, shielded, 200, DamageKind::Magical);
    s.advance(100.ms());
    // Control: the barrier takes all of it.
    s.observe_damage_since(struck, shielded).assert_eq(0);
    s.observe_damage_since(struck, bonded)
        .by_ability(Ab::FATAL_BONDS)
        .assert_gt(0);
}
