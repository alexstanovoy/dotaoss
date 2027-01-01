//! Shuriken Toss (`bounty_hunter_shuriken_toss`) and Track (`bounty_hunter_track`) tests
//! for Bounty Hunter (`npc_dota_hero_bounty_hunter`).

use dotaoss_proto::{
    AbilityId as Ab, ControlKind, EffectId as Ef, HeroId, ItemId, TalentSlot, Team, Ticks,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset,
};

use super::fx;
use dotaoss_testkit::Observed;
use dotaoss_testkit::SeatHandle;

#[test]
fn shuriken_toss_ranks_1_to_4_damage_mana_cd_slow_l10r_l20r_and_kaya() {
    // Shuriken Toss: bonus_damage 100/170/240/310 (+160 L20R TalentSlot::of::<5>() -> 470),
    // mana 75/85/95/105, CD 5s, cast_point 0.3s, slow 100% (min MS 100) for 0.35s (+0.35s L10R -> 0.70s).
    // Target: L1 Sven (MR 27% -> keep 0.73):
    //   R1: 100 * 0.73 = 73
    //   R2: 170 * 0.73 = 124.1 -> 124
    //   R3: 240 * 0.73 = 175.2 -> 175
    //   R4: 310 * 0.73 = 226.3 -> 226
    //   R4 + L20R: 470 * 0.73 = 343.1 -> 343
    //   R4 + L20R + Kaya (+8%): 470 * 1.08 * 0.73 = 370.5 -> 371.
    let (mut s, [bh, foe]) = TestServer::arena([
        Seat::rad(HeroId::BOUNTY_HUNTER)
            .level(20)
            .learn(Ab::SHURIKEN_TOSS, 1),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(300)
            .items(["item_heart", "item_heart"]),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    let ranks = [(1, 71..=75), (2, 122..=126), (3, 173..=177), (4, 224..=229)];
    for (rank, exp_dmg) in ranks {
        if rank > 1 {
            s.hero(bh).learn(Ab::SHURIKEN_TOSS, 1);
        }
        s.hero(bh).refresh_hero(true, true);
        s.hero(foe).refresh_hero(false, true);
        s.advance(100.ms());
        let mk = s.checkpoint();
        s.hero(bh).cast_on(Ab::SHURIKEN_TOSS, foe).until_hit_on(foe);
        s.observe(bh)
            .ability(Ab::SHURIKEN_TOSS)
            .cooldown
            .assert_in(Interval::data(
                &format!("R{rank} Shuriken CD 5s"),
                4.2.s()..=5.0.s(),
            ));
        s.observe_damage_since(mk, foe)
            .by_ability(Ab::SHURIKEN_TOSS)
            .assert_in(Interval::data(
                &format!("R{rank} Shuriken Magical dmg"),
                exp_dmg,
            ));
        // 100% slow clamps target MS to minimum 100 immediately on impact.
        s.observe(foe).move_speed.assert_eq(fx(100));
        s.advance(500.ms());
        s.observe(foe).move_speed.assert_eq(fx(325));
    }

    // Learn L10R (+0.35s slow -> 0.70s) and L20R (+160 dmg -> 470 raw -> 343 net).
    s.hero(bh)
        .talent(TalentSlot::of::<1>())
        .talent(TalentSlot::of::<2>())
        .talent(TalentSlot::of::<5>())
        .refresh_hero(true, true);
    s.hero(foe).refresh_hero(false, true);
    s.advance(100.ms());
    let m_t = s.checkpoint();
    s.hero(bh).cast_on(Ab::SHURIKEN_TOSS, foe).until_hit_on(foe);
    s.observe_damage_since(m_t, foe)
        .by_ability(Ab::SHURIKEN_TOSS)
        .assert_in(Interval::data("R4 + L20R Shuriken dmg 343", 340..=346));
    s.advance(500.ms());
    s.observe(foe).move_speed.assert_eq(fx(100));
    s.advance(400.ms());
    s.observe(foe).move_speed.assert_eq(fx(325));

    // Kaya (+6% spell amp in 7.42a): 470 * 1.06 * 0.73 = 363.7 -> 364.
    s.hero(bh).item("item_kaya").refresh_hero(true, true);
    s.hero(foe).refresh_hero(false, true);
    s.advance(100.ms());
    let m_k = s.checkpoint();
    s.hero(bh).cast_on(Ab::SHURIKEN_TOSS, foe).until_hit_on(foe);
    s.observe_damage_since(m_k, foe)
        .by_ability(Ab::SHURIKEN_TOSS)
        .assert_in(Interval::data(
            "R4 + L20R + Kaya (+6%) Shuriken dmg 364",
            360..=368,
        ));
}

#[test]
fn shuriken_toss_cast_range_scepter_aether_and_scepter_cd() {
    // Shuriken cast range: 375/425/475/525; Scepter sets cast range to 600 (+200 Aether -> 800).
    // Check cast from stationary position vs walking + verify Scepter CD (5s vs 6s in live Dota 7029).
    let (mut s, [bh, foe]) = TestServer::arena([
        Seat::rad(HeroId::BOUNTY_HUNTER)
            .level(18)
            .skills(&[(Ab::SHURIKEN_TOSS, 1), (Ab::JINADA, 4)]),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(450)
            .items(["item_heart", "item_heart"]),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // R1 (375u): target at 450u requires BH to walk east.
    s.hero(bh).cast_on(Ab::SHURIKEN_TOSS, foe).until_cast();
    s.observe(bh).pos.assert_within(
        arena_east(75),
        Interval::data("R1 375u range walks ~75u east", fx(0)..=fx(40)),
    );

    // R4 (525u): casts from ARENA_WEST to 450u without moving; target at 570u requires walking.
    s.hero(bh)
        .learn(Ab::SHURIKEN_TOSS, 3)
        .at(ARENA_WEST)
        .hold()
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(bh).cast_on(Ab::SHURIKEN_TOSS, foe).until_cast();
    s.observe(bh).pos.assert_within(
        ARENA_WEST,
        Interval::data("R4 525u casts at 450u without moving", fx(0)..=fx(8)),
    );

    s.hero(foe).at(arena_east(570)).hold();
    s.hero(bh).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(bh).cast_on(Ab::SHURIKEN_TOSS, foe).until_cast();
    s.observe(bh).pos.assert_within(
        arena_east(45),
        Interval::data("R4 525u walks ~45u east for 570u target", fx(0)..=fx(35)),
    );

    // Scepter (600u): casts at 570u without moving!
    s.hero(bh)
        .scepter()
        .at(ARENA_WEST)
        .hold()
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(bh).cast_on(Ab::SHURIKEN_TOSS, foe).until_cast();
    s.observe(bh).pos.assert_within(
        ARENA_WEST,
        Interval::data("Scepter 600u casts at 570u without moving", fx(0)..=fx(8)),
    );
    s.observe(bh)
        .ability(Ab::SHURIKEN_TOSS)
        .cooldown
        .assert_in(Interval::data(
            "Scepter Shuriken CD (5s)",
            4.6.s()..=5.1.s(),
        ));

    // Scepter + Aether Lens (+200 -> 800u): casts at 760u without moving!
    s.hero(foe).at(arena_east(760)).hold();
    s.hero(bh)
        .item("item_aether_lens")
        .at(ARENA_WEST)
        .hold()
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(bh).cast_on(Ab::SHURIKEN_TOSS, foe).until_cast();
    s.observe(bh).pos.assert_within(
        ARENA_WEST,
        Interval::data(
            "Scepter + Aether 800u casts at 760u without moving",
            fx(0)..=fx(8),
        ),
    );
}

#[test]
fn shuriken_toss_scepter_applies_jinada_damage_on_primary_and_bounce_and_respects_break() {
    // Scepter Shuriken Toss applies Jinada bonus Physical damage (175 * 0.82645 = 144.6 on L1 Lina)
    // ON TOP OF Shuriken Magical damage (310 * 0.7219 = 223.8 -> ~224; with R3 Track +14%:
    // Shuriken 310*1.14*0.7219 = 255 + Jinada 175*1.14*0.82645 = 165 -> ~420 total!).
    // Test on ranged L1 Lina (MR 27.81%, armor 3.5 -> 0.82645) primary + Tracked bounce target + Break!
    let (mut s, [bh, primary, tracked]) = TestServer::arena([
        Seat::rad(HeroId::BOUNTY_HUNTER)
            .level(18)
            .skills(&[(Ab::SHURIKEN_TOSS, 4), (Ab::JINADA, 4), (Ab::TRACK, 3)])
            .scepter(),
        Seat::dire(HeroId::LINA)
            .level(1)
            .east(300)
            .items(["item_heart", "item_heart"]),
        Seat::dire(HeroId::LINA)
            .level(1)
            .east(750)
            .items(["item_heart", "item_heart"]),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Track secondary Lina, throw Scepter Shuriken at untracked primary Lina -> bounces to tracked!
    s.hero(bh).cast_on(Ab::TRACK, tracked).until_cast();
    let m1 = s.checkpoint();
    s.hero(bh)
        .cast_on(Ab::SHURIKEN_TOSS, primary)
        .until_hit_on(tracked);
    s.advance(100.ms());
    // Primary untracked Lina: 224 Shuriken + 145 Jinada = ~369 total!
    s.observe_damage_since(m1, primary)
        .assert_in(Interval::data(
            "Scepter Shuriken primary total (~224 Magical + ~145 Jinada Physical = ~369)",
            362..=376,
        ));
    // Tracked secondary Lina (+14% Track amp): ~255 Shuriken + ~165 Jinada = ~420 total!
    s.observe_damage_since(m1, tracked)
        .assert_in(Interval::data(
            "Scepter Shuriken bounced tracked target total (~255 + ~165 = ~420)",
            412..=428,
        ));

    // Under Break: Scepter Shuriken deals ONLY Shuriken Magical damage (~224), NO Jinada!
    s.hero(bh).refresh_hero(true, true);
    s.hero(primary).refresh_hero(false, true);
    s.hero(primary).control(bh, ControlKind::Break, 3.s());
    s.advance(100.ms());
    let m_brk = s.checkpoint();
    s.hero(bh)
        .cast_on(Ab::SHURIKEN_TOSS, primary)
        .until_hit_on(primary);
    s.advance(100.ms());
    s.observe_damage_since(m_brk, primary)
        .assert_in(Interval::data(
            "Broken Scepter Shuriken deals Magical dmg only (~224, no Jinada)",
            219..=229,
        ));
}

#[test]
fn shuriken_toss_bounce_range_creep_primary_linkens_lotus_blink_disjoint_and_bkb() {
    // 1. Throwing Shuriken at an untracked melee creep bounces 1200u to Tracked hero, NOT untracked hero,
    //    and NOT Tracked hero outside 1200u.
    // 2. Linken's on primary blocks Shuriken (0 dmg).
    // 3. Lotus Orb reflects Shuriken back onto BH (both take Shuriken damage).
    // 4. Blink Dagger disjoints Shuriken mid-flight (0 dmg).
    // 5. Bounced Shuriken onto BKB-active Tracked enemy deals 40% Magical dmg (~103) and does NOT slow!
    let (mut s, [bh, f1, f2, f_far, f_link]) = TestServer::arena([
        Seat::rad(HeroId::BOUNTY_HUNTER)
            .level(18)
            .skills(&[(Ab::SHURIKEN_TOSS, 4), (Ab::TRACK, 3)]),
        Seat::dire(HeroId::SVEN).level(1).east(650).items([
            "item_lotus_orb",
            "item_heart",
            "item_heart",
        ]),
        Seat::dire(HeroId::SVEN).level(1).offset(650, 220).items([
            "item_black_king_bar",
            "item_blink",
            "item_heart",
            "item_heart",
        ]),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(1600)
            .item("item_heart"),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .offset(350, 220)
            .items(["item_sphere", "item_heart"]),
    ])
    .passive()
    .build();
    let creep = s.spawn_demo_melee_creep(bh, Team::Dire, arena_east(300));
    s.unit(creep).hold();
    s.advance(100.ms());

    // 1. Track f1 (350u from creep) and f_far (1300u > 1200u bounce_aoe from creep); leave f2 untracked.
    s.hero(bh).cast_on(Ab::TRACK, f1).until_cast();
    s.hero(bh)
        .at(arena_east(950))
        .hold()
        .refresh_hero(true, true);
    s.hero(bh).cast_on(Ab::TRACK, f_far).until_cast();
    s.hero(bh).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.advance(100.ms());

    let m1 = s.checkpoint();
    s.hero(bh)
        .cast_on(Ab::SHURIKEN_TOSS, creep)
        .until_hit_on(f1);
    s.advance(600.ms());
    s.observe_damage_since(m1, creep)
        .by_ability(Ab::SHURIKEN_TOSS)
        .assert_in(Interval::data(
            "Shuriken hits primary creep (310, 0 MR)",
            305..=315,
        ));
    // Tracked f1: 310 * 1.14 * 0.73 = 258.
    s.observe_damage_since(m1, f1)
        .by_ability(Ab::SHURIKEN_TOSS)
        .assert_in(Interval::data(
            "Bounced Shuriken hits Tracked f1 (~258)",
            252..=264,
        ));
    s.observe_damage_since(m1, f2)
        .by_ability(Ab::SHURIKEN_TOSS)
        .assert_eq(0);
    s.observe_damage_since(m1, f_far)
        .by_ability(Ab::SHURIKEN_TOSS)
        .assert_eq(0);

    // 2. Direct cast on Linken's-ready f_link is blocked completely (0 dmg).
    s.hero(bh).refresh_hero(true, true);
    s.advance(100.ms());
    let m_link = s.checkpoint();
    s.hero(bh).cast_on(Ab::SHURIKEN_TOSS, f_link).until_cast();
    s.advance(700.ms());
    s.observe_damage_since(m_link, f_link)
        .by_ability(Ab::SHURIKEN_TOSS)
        .assert_eq(0);

    // 3. Lotus Orb reflects Shuriken back onto BH (both take Shuriken damage).
    s.hero(f1)
        .at(arena_offset(420, 100))
        .hold()
        .refresh_hero(true, true);
    s.hero(bh).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(f1)
        .use_item_on(ItemId::LOTUS_ORB, f1)
        .until_effect(f1, Ef::LOTUS_ORB_ACTIVE);
    let m_lot = s.checkpoint();
    s.hero(bh).cast_on(Ab::SHURIKEN_TOSS, f1).until_hit_on(f1);
    s.advance(600.ms());
    s.observe_damage_since(m_lot, f1)
        .by_ability(Ab::SHURIKEN_TOSS)
        .assert_in(Interval::data("Primary Shuriken hits Lotus f1", 215..=268));
    s.observe_damage_since(m_lot, bh)
        .by_ability(Ab::SHURIKEN_TOSS)
        .assert_in(Interval::data(
            "Lotus reflected Shuriken hits BH",
            200..=245,
        ));

    // 4. Blink Dagger disjoints Shuriken mid-flight (0 dmg).
    s.hero(f2).at(arena_east(450)).hold();
    s.hero(bh).refresh_hero(true, true);
    s.advance(100.ms());
    let m_blk = s.checkpoint();
    s.hero(bh).cast_on(Ab::SHURIKEN_TOSS, f2).until_cast();
    s.advance(100.ms());
    s.hero(f2)
        .use_item_on("item_blink", arena_east(1200))
        .until_cast();
    s.advance(1.2.s());
    s.observe_damage_since(m_blk, f2)
        .by_ability(Ab::SHURIKEN_TOSS)
        .assert_eq(0);

    // 5. Bounced Shuriken onto BKB-active Tracked f2 deals 40% Magical damage and does NOT slow!
    // Activate BKB FIRST (BKB basic-dispels pre-existing Track), then cast BKB-piercing Track!
    s.dispel(f1, false, false);
    s.hero(f2)
        .at(arena_east(600))
        .hold()
        .refresh_hero(true, true);
    s.hero(bh).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(f2).use_item("item_black_king_bar").until_cast();
    s.hero(bh).cast_on(Ab::TRACK, f2).until_cast();
    let creep2 = s.spawn_demo_melee_creep(bh, Team::Dire, arena_offset(260, 120));
    s.unit(creep2).hold();
    s.advance(100.ms());
    let m_bkb = s.checkpoint();
    s.hero(bh)
        .cast_on(Ab::SHURIKEN_TOSS, creep2)
        .until_hit_on(f2);
    s.observe(f2).move_speed.assert_eq(fx(325));
    // 310 * 1.14 (Track) * 0.73 (base+INT MR) * 0.40 (BKB 60% MR) = 103.2!
    s.observe_damage_since(m_bkb, f2)
        .by_ability(Ab::SHURIKEN_TOSS)
        .assert_in(Interval::data(
            "Bounced Shuriken on BKB Tracked f2 = 103",
            98..=108,
        ));
}

#[test]
fn track_ranks_1_to_3_damage_amp_cd_dispel_bkb_pierce_true_sight_and_ally_damage() {
    // Track: CD 6/5/4s, mana 50, cast point 0.3s, cast range 1000, duration 25s,
    // target_damage_amp = +6 / 10 / 14%, Basic-dispellable, pierces BKB, reveals Silver Edge invis!
    // Check BOTH BH's own Dagon R1 (400 raw Magical) AND ally's Dagon R1 on Tracked L1 Sven (MR 27%, 292 base):
    //   Untracked: 400 * 0.73        = 292
    //   R1 (+6%):  400 * 1.06 * 0.73 = 309.5 -> 310
    //   R2 (+10%): 400 * 1.10 * 0.73 = 321.2 -> 321
    //   R3 (+14%): 400 * 1.14 * 0.73 = 332.9 -> 333!
    let (mut s, [bh, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::BOUNTY_HUNTER)
            .level(18)
            .learn(Ab::TRACK, 1)
            .item("item_dagon"),
        Seat::rad(HeroId::LION)
            .level(1)
            .offset(0, 200)
            .item("item_dagon"),
        Seat::dire(HeroId::SVEN).level(1).east(350).items([
            "item_black_king_bar",
            "item_silver_edge",
            "item_heart",
            "item_heart",
        ]),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Control: untracked Dagon = 292.
    let m0 = s.checkpoint();
    s.hero(bh).use_item_on("item_dagon", foe).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m0, foe)
        .by_item("item_dagon")
        .assert_in(Interval::data("Untracked Dagon dmg = 292", 290..=294));

    // R1 (+6%, CD 6s), R2 (+10%, CD 5s), R3 (+14%, CD 4s).
    for (rank, exp_dmg, exp_cd) in [
        (1, 307..=312, 5.5.s()..=6.0.s()),
        (2, 319..=324, 4.5.s()..=5.0.s()),
        (3, 330..=336, 3.5.s()..=4.0.s()),
    ] {
        if rank > 1 {
            s.hero(bh).learn(Ab::TRACK, 1);
        }
        s.hero(bh).refresh_hero(true, true);
        s.hero(foe).refresh_hero(false, true);
        s.advance(100.ms());
        s.hero(bh).cast_on(Ab::TRACK, foe).until_cast();
        s.observe(bh)
            .ability(Ab::TRACK)
            .cooldown
            .assert_in(Interval::data(&format!("R{rank} Track CD"), exp_cd));
        let mk = s.checkpoint();
        s.hero(bh).use_item_on("item_dagon", foe).until_cast();
        s.advance(100.ms());
        s.observe_damage_since(mk, foe)
            .by_item("item_dagon")
            .assert_in(Interval::data(
                &format!("R{rank} Track BH Dagon dmg"),
                exp_dmg,
            ));
    }

    // Ally (Lion) Dagon on R3 Tracked foe: check whether Track amplifies ALL incoming damage (+14% = 333)
    // or only BH's damage (292)!
    s.hero(foe).refresh_hero(false, true);
    s.advance(100.ms());
    let m_ally = s.checkpoint();
    s.hero(ally).use_item_on("item_dagon", foe).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_ally, foe)
        .by_item("item_dagon")
        .assert_in(Interval::data(
            "Ally Dagon on R3 Tracked foe = 333 (+14%)",
            330..=336,
        ));

    // Basic Dispel (remove_positive=false removes debuffs!) removes Track -> BH Dagon reverts to 292!
    s.dispel(foe, false, false);
    s.hero(bh).refresh_hero(true, true);
    s.hero(foe).refresh_hero(false, true);
    s.advance(100.ms());
    let m_disp = s.checkpoint();
    s.hero(bh).use_item_on("item_dagon", foe).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_disp, foe)
        .by_item("item_dagon")
        .assert_in(Interval::data(
            "Dispelled Track reverts Dagon to 292",
            290..=294,
        ));

    // Pierces BKB + True Sight reveals Silver Edge invisibility (`invisible == false`)!
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.hero(bh).cast_on(Ab::TRACK, foe).until_cast();
    s.hero(foe).use_item("item_silver_edge").until_cast();
    s.advance(700.ms());
    s.observe(foe)
        .has_effect(Ef::SILVER_EDGE_INVIS)
        .assert_true();
    s.observe(foe).invisible.assert_false();
}

#[test]
fn track_linkens_lotus_and_spirit_bear_interaction() {
    // 1. Linken's Sphere blocks Track on cast (foe takes normal 292 Dagon, not 333).
    // 2. Lotus Orb reflects Track back onto BH (BH takes +14% amp from foe's Dagon!).
    // 3. Check Track cast on Lone Druid's Spirit Bear (compare data.rs NOT_CREEP_HERO vs live Dota 7029).
    let (mut s, [bh, foe, ld]) = TestServer::arena([
        Seat::rad(HeroId::BOUNTY_HUNTER)
            .level(18)
            .learn(Ab::TRACK, 3)
            .items(["item_dagon", "item_heart"]),
        Seat::dire(HeroId::SVEN).level(1).east(350).items([
            "item_sphere",
            "item_lotus_orb",
            "item_dagon",
            "item_heart",
        ]),
        Seat::dire(HeroId::LONE_DRUID).level(6).offset(350, 220),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // 1. Linken's blocks Track.
    // Note: Sven + Linken's (+17 INT -> +1.7% MR -> 29.12% MR -> 400 * 0.7088 = 283.5 untracked vs 323 tracked).
    s.hero(bh).cast_on(Ab::TRACK, foe).until_cast();
    let m_link = s.checkpoint();
    s.hero(bh).use_item_on("item_dagon", foe).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_link, foe)
        .by_item("item_dagon")
        .assert_in(Interval::data(
            "Linken's blocked Track -> untracked Dagon ~284",
            280..=288,
        ));

    // 2. Lotus Orb reflects Track onto BH (Linken's now on CD!).
    // L18 BH untracked Dagon = 271; Tracked (+14%) = 271 * 1.14 = 309!
    s.hero(bh).refresh_hero(true, true);
    s.hero(foe)
        .use_item_on(ItemId::LOTUS_ORB, foe)
        .until_effect(foe, Ef::LOTUS_ORB_ACTIVE);
    s.hero(bh).cast_on(Ab::TRACK, foe).until_cast();
    let m_lot = s.checkpoint();
    s.hero(foe).use_item_on("item_dagon", bh).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_lot, bh)
        .by_item("item_dagon")
        .assert_in(Interval::data(
            "Lotus reflected Track amplifies Dagon on BH (= 309)",
            305..=313,
        ));

    // 3. Track on Spirit Bear: untacked Dagon (25% MR -> 300) vs Tracked (+14% -> 341)!
    s.hero(ld).cast(Ab::SPIRIT_BEAR).until_cast();
    s.advance(300.ms());
    let bear = s.summoned(ld, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0);
    s.unit(bear).at(arena_offset(350, -180)).hold();
    s.advance(100.ms());
    s.hero(bh).refresh_hero(true, true);
    let m_bear0 = s.checkpoint();
    s.hero(bh).use_item_on("item_dagon", bear).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_bear0, bear)
        .by_item("item_dagon")
        .assert_in(Interval::data(
            "Untracked Spirit Bear Dagon = 300 (25% MR)",
            296..=304,
        ));
    s.hero(bh).refresh_hero(true, true);
    s.hero(bh).cast_on(Ab::TRACK, bear).until_cast();
    let m_bear1 = s.checkpoint();
    s.hero(bh).use_item_on("item_dagon", bear).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_bear1, bear)
        .by_item("item_dagon")
        .assert_in(Interval::data(
            "Tracked Spirit Bear Dagon = 341 (+14%)",
            337..=345,
        ));
}

#[test]
fn shuriken_toss_backpack_scepter_mid_flight_checks_scepter_on_impact() {
    // Live Dota 7029: Shuriken checks Aghanim's Scepter dynamically on impact — backpacking Scepter
    // mid-flight deals only Shuriken Magical damage (222 on L1 Lina), NO Jinada bonus damage.
    let (mut s, [bh, foe]) = TestServer::arena([
        Seat::rad(HeroId::BOUNTY_HUNTER)
            .level(18)
            .skills(&[(Ab::SHURIKEN_TOSS, 4), (Ab::JINADA, 4)])
            .item("item_ultimate_scepter"),
        Seat::dire(HeroId::LINA)
            .level(1)
            .east(550)
            .items(["item_heart", "item_heart"]),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Control: with Scepter equipped at impact, deals 367 (Shuriken 222 + Jinada 145).
    let m_ctrl = s.checkpoint();
    s.hero(bh).cast_on(Ab::SHURIKEN_TOSS, foe).until_hit_on(foe);
    s.advance(100.ms());
    s.observe_damage_since(m_ctrl, foe)
        .assert_in(Interval::data(
            "Control: Scepter equipped at impact deals Shuriken (222) + Jinada (145) = 367",
            367..=367,
        ));

    // Backpacking Scepter mid-flight: 222 and no Jinada.
    s.hero(bh).refresh_hero(true, true);
    s.hero(foe).refresh_hero(false, true);
    s.advance(100.ms());
    let m1 = s.checkpoint();
    s.hero(bh).cast_on(Ab::SHURIKEN_TOSS, foe).until_cast();
    s.hero(bh).backpack("item_ultimate_scepter", 0);
    s.advance(800.ms());
    s.observe_damage_since(m1, foe).assert_in(Interval::data(
        "Backpacked Scepter mid-flight deals Shuriken Magical only (222)",
        222..=222,
    ));
}

#[test]
fn shuriken_toss_does_not_cancel_tp_and_direct_bkb_cast() {
    // 1. Shuriken Toss applies a 100% slow (not a stun) and does NOT interrupt enemy TP Scroll.
    // 2. Direct Shuriken Toss cast on a BKB-active enemy hero deals 40% Magical dmg (~91) and no slow!
    let (mut s, [bh, foe]) = TestServer::arena([
        Seat::rad(HeroId::BOUNTY_HUNTER)
            .level(18)
            .learn(Ab::SHURIKEN_TOSS, 4),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(350)
            .items(["item_black_king_bar", "item_heart"]),
    ])
    .passive()
    .build();
    s.hero(foe).refresh_hero(true, true);
    s.advance(100.ms());

    // 1. Direct Shuriken Toss on BKB-active Sven (310 * 0.73 * 0.40 = 90.5 -> ~91, MS stays 325).
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let m_bkb = s.checkpoint();
    s.hero(bh).cast_on(Ab::SHURIKEN_TOSS, foe).until_hit_on(foe);
    s.observe(foe).move_speed.assert_eq(fx(325));
    s.observe_damage_since(m_bkb, foe)
        .by_ability(Ab::SHURIKEN_TOSS)
        .assert_in(Interval::data(
            "Direct Shuriken on BKB deals 40% Magical (~91)",
            86..=96,
        ));

    // 2. Shuriken Toss slow does NOT cancel enemy TP Scroll to Dire fountain.
    s.hero(bh).refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(foe).use_item_on(
        "item_tpscroll",
        dotaoss_proto::Vec2::from_ints(15_000, 15_000),
    );
    s.advance(200.ms());
    s.hero(bh).cast_on(Ab::SHURIKEN_TOSS, foe).until_hit_on(foe);
    s.advance(3.5.s());
    s.observe(foe).pos.assert_within(
        dotaoss_proto::Vec2::from_ints(15_000, 15_000),
        Interval::data("Shuriken slow does not cancel TP Scroll", fx(0)..=fx(1800)),
    );
}

#[test]
fn track_cleared_on_aegis_reincarnation() {
    // Aegis death triggers strong dispel / death cleanup, clearing Track on reincarnation!
    let (mut s, [bh, foe]) = TestServer::arena([
        Seat::rad(HeroId::BOUNTY_HUNTER)
            .level(18)
            .learn(Ab::TRACK, 3)
            .item("item_dagon"),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(350)
            .item("item_aegis"),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(bh).cast_on(Ab::TRACK, foe).until_cast();
    s.set_hp(foe, 100);
    s.hero(bh).use_item_on("item_dagon", foe).until_cast();
    s.advance(5.5.s());
    s.observe(foe).alive.assert_true();

    // After Aegis reincarnation, Track should be gone -> Dagon deals untracked 292 (not 333).
    s.hero(bh).refresh_hero(true, true);
    s.advance(100.ms());
    let m_post = s.checkpoint();
    s.hero(bh).use_item_on("item_dagon", foe).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_post, foe)
        .by_item("item_dagon")
        .assert_in(Interval::data(
            "Aegis clears Track -> untracked Dagon = 292",
            289..=295,
        ));
}

#[test]
fn shuriken_toss_impact_time_after_cast_at_300_and_390_units() {
    // Shuriken Toss speed 1000, CD 5s. The cooldown starts with the cast, so the CD left on the
    // impact tick measures the flight. The missile flies from the tick it is thrown in and hits
    // at the target's hull (24u), so it takes 8 ticks over 300u and 10 over 390u. Live Dota 7029
    // logs 4.8s and 4.7s, its cooldown getter stepping every 0.1s.
    let (mut s, [bh, near, far]) = TestServer::arena([
        Seat::rad(HeroId::BOUNTY_HUNTER)
            .level(20)
            .learn(Ab::SHURIKEN_TOSS, 4),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(300)
            .items(["item_heart", "item_heart"]),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .at(arena_offset(0, 390))
            .items(["item_heart", "item_heart"]),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.hero(bh)
        .cast_on(Ab::SHURIKEN_TOSS, near)
        .until_hit_on(near);
    s.observe(bh)
        .ability(Ab::SHURIKEN_TOSS)
        .cooldown
        .assert_eq_10hz(s.ticks_to_dur(Ticks::new(5 * 30 - 8)));
    s.hero(bh).refresh_hero(true, true);
    s.advance(1.0.s());
    s.hero(bh).cast_on(Ab::SHURIKEN_TOSS, far).until_hit_on(far);
    s.observe(bh)
        .ability(Ab::SHURIKEN_TOSS)
        .cooldown
        .assert_eq_10hz(s.ticks_to_dur(Ticks::new(5 * 30 - 10)));
}

/// Bounty Hunter with the Scepter and rank 4 Shuriken Toss and Jinada, and Lina to throw at.
fn scepter_toss(guard: bool) -> (TestServer, [SeatHandle; 2]) {
    let mut lina = Seat::dire(HeroId::LINA).east(400).item("item_heart");
    if guard {
        lina = lina.item("item_crimson_guard");
    }
    TestServer::arena([
        Seat::rad(HeroId::BOUNTY_HUNTER)
            .level(15)
            .skills(&[(Ab::JINADA, 4), (Ab::SHURIKEN_TOSS, 4)])
            .scepter(),
        lina,
    ])
    .passive()
    .build()
}

/// What one Shuriken Toss, with the Jinada in it, takes off `victim`.
fn toss(s: &mut TestServer, bounty_hunter: SeatHandle, victim: SeatHandle) -> Observed<i32> {
    let thrown = s.checkpoint();
    s.hero(bounty_hunter)
        .cast_on(Ab::SHURIKEN_TOSS, victim)
        .until_cast();
    s.advance(900.ms());
    s.observe_damage_since(thrown, victim).total()
}

#[test]
#[ignore = "pv3 RED: The Jinada of a Scepter Shuriken Toss is not raised by spell amplification"]
fn jinada_of_a_scepter_shuriken_grows_with_spell_amplification() {
    let (mut s, [bounty_hunter, lina]) = scepter_toss(false);
    s.advance(100.ms());
    // Control: 310 magical and 175 physical are 222 and 145 on Lina.
    toss(&mut s, bounty_hunter, lina).assert_eq(367);
    s.hero(lina).set_pools(100, 100);
    s.hero(bounty_hunter)
        .item("item_kaya")
        .refresh_hero(true, true);
    s.advance(100.ms());
    // Kaya's 6 % raises both: 235 and 154.
    toss(&mut s, bounty_hunter, lina).assert_eq(389);
}

#[test]
#[ignore = "pv3 RED: The Jinada of a Scepter Shuriken Toss passes a damage block by"]
fn jinada_of_a_scepter_shuriken_meets_a_damage_block() {
    let (mut s, [bounty_hunter, lina]) = scepter_toss(true);
    s.advance(100.ms());
    s.observe(lina).max_hp.assert_eq(1670);
    s.hero(lina).use_item("item_crimson_guard").until_cast();
    // 222 magical, and 175 less the block of 45 and 2 % of 1670 through her armor: 60.
    toss(&mut s, bounty_hunter, lina).assert_eq(282);
}
