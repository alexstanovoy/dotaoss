//! Starbreaker (`dawnbreaker_fire_wreath`) and Luminosity (`dawnbreaker_luminosity`) tests
//! for Dawnbreaker (`npc_dota_hero_dawnbreaker`).

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_proto::{
    AbilityId as Ab, ControlKind, EffectId as Ef, HeroId, StatusFlags, TalentSlot, Team,
};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, TestServer, arena_east, arena_offset,
};

use super::fx;
use dotaoss_testkit::UnitHandle;

#[test]
fn starbreaker_ranks_damage_stun_self_stun_flags_l25r_cd_and_tp_cancel() {
    // Starbreaker: mana 110, CD 17/15/13/11s (-4s L25R TalentSlot::of::<7>() -> 7s), duration 1.1s,
    // 2 swipes (+20/35/50/65 bonus dmg) + 1 smash (+20/35/50/65 bonus dmg, stun 0.6/0.8/1.0/1.2s),
    // self-stun 0.2s after final smash, caster flags (non-Shard): disarmed=true, silenced=false, phased=true.
    // Ranged target: L1 Lina (3.5 armor -> 0.82645 phys mult, 0 innate melee damage block).
    // L25 DB at Night: STR = 25 + 24*3.4 = 106.6 -> 106 -> base dmg 136..140 (avg 138).
    //   R1 (+20 each x 3): 3 * 158 * 0.82645 = 391.7 (~384..=400)
    //   R4 (+65 each x 3): 3 * 203 * 0.82645 = 503.3 (~494..=512).
    let (mut s, [db, foe]) = TestServer::arena([
        Seat::rad(HeroId::DAWNBREAKER)
            .level(25)
            .learn(Ab::STARBREAKER, 1),
        Seat::dire(HeroId::LINA)
            .level(1)
            .east(160)
            .items(["item_heart", "item_heart"]),
    ])
    .night()
    .passive()
    .build();
    s.hero(foe).refresh_hero(true, true);
    s.advance(100.ms());

    // R1: CD 17s, caster flags mid-swing, 3-hit total ~392, smash stun 0.6s.
    let m1 = s.checkpoint();
    s.hero(db).cast_on(Ab::STARBREAKER, arena_east(160));
    s.advance(500.ms());
    s.observe(db).disarmed.assert_true();
    s.observe(db).silenced.assert_false();
    s.observe(db).phased.assert_true();
    s.observe(db)
        .ability(Ab::STARBREAKER)
        .cooldown
        .assert_in(Interval::data("R1 Starbreaker CD 17s", 16.0.s()..=17.0.s()));
    s.advance(900.ms());
    s.observe(foe).stunned.assert_true();
    s.observe_damage_since(m1, foe).assert_in(Interval::data(
        "R1 Starbreaker 3-hit total on L1 Lina (~392)",
        382..=402,
    ));
    // R1 stun is 0.6s -> gone after 0.8s.
    s.advance(800.ms());
    s.observe(foe).stunned.assert_false();

    // R4 + L25R (-4s CD -> 7s): 3-hit total ~503, smash stun 1.2s (stunned at 0.8s after smash, free at 1.4s).
    s.hero(db)
        .learn(Ab::STARBREAKER, 3)
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<2>())
        .talent(TalentSlot::of::<5>())
        .talent(TalentSlot::of::<7>())
        .at(ARENA_WEST)
        .hold()
        .refresh_hero(true, true);
    s.hero(foe)
        .at(arena_east(160))
        .hold()
        .refresh_hero(true, true);
    s.advance(100.ms());

    // Also test cancelling enemy TP Scroll via Starbreaker!
    s.hero(foe).use_item_on(
        "item_tpscroll",
        dotaoss_proto::Vec2::from_ints(15_000, 15_000),
    );
    s.advance(100.ms());
    let m4 = s.checkpoint();
    s.hero(db).cast_on(Ab::STARBREAKER, arena_east(160));
    s.advance(1.3.s());
    s.observe(db)
        .ability(Ab::STARBREAKER)
        .cooldown
        .assert_in(Interval::data(
            "R4 + L25R Starbreaker CD 7s (~5.8s left)",
            5.3.s()..=6.2.s(),
        ));
    s.observe(foe).stunned.assert_true();
    s.observe_damage_since(m4, foe).assert_in(Interval::data(
        "R4 Starbreaker 3-hit total on L1 Lina (~503)",
        492..=515,
    ));
    s.advance(800.ms());
    s.observe(foe).stunned.assert_true();
    s.advance(600.ms());
    s.observe(foe).stunned.assert_false();
    s.advance(2.0.s());
    s.observe(foe).pos.assert_within(
        arena_east(160),
        Interval::data("Starbreaker cancelled enemy TP Scroll", fx(0)..=fx(40)),
    );
}

#[test]
fn starbreaker_shard_debuff_immunity_50pct_mr_215_ms_floor_and_mutual_exclusion() {
    // Aghanim's Shard on Starbreaker:
    // - Grants Debuff Immunity + 50% Magic Resistance during combo (L10 DB base MR ~27.85% ->
    //   with +50% MR: 400 Dagon * 0.7215 * 0.50 = 144 vs 289 without Shard!).
    // - Movement speed penalty -35% with 215 MS floor (base 300 -> 215; with Boots of Travel 390 -> 253.5!).
    // - Cannot cast Celestial Hammer during Shard Starbreaker, nor Starbreaker while Hammer is out.
    // - Non-Shard Starbreaker is interrupted by Root; Shard Starbreaker is NOT interrupted by Root!
    let (mut s, [db, foe]) = TestServer::arena([
        Seat::rad(HeroId::DAWNBREAKER)
            .level(10)
            .skills(&[(Ab::STARBREAKER, 4), (Ab::CELESTIAL_HAMMER, 4)]),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(350)
            .items(["item_dagon", "item_heart"]),
    ])
    .night()
    .passive()
    .build();
    s.advance(100.ms());

    // 1. Mutual exclusion: throwing Celestial Hammer blocks Starbreaker (0 CD).
    s.hero(db)
        .cast_on(Ab::CELESTIAL_HAMMER, arena_east(800))
        .until_cast();
    s.hero(db)
        .try_cast_on(Ab::STARBREAKER, arena_east(200))
        .allow_rejected();
    s.advance(300.ms());
    s.observe(db)
        .ability(Ab::STARBREAKER)
        .cooldown
        .assert_eq(Duration::ZERO);
    s.advance(3.2.s());

    // 2. Shard Starbreaker: Debuff Immune, 215 MS floor (base 300), +50% MR (~144 Dagon), blocks Hammer!
    s.hero(db)
        .shard()
        .at(ARENA_WEST)
        .hold()
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.observe(db).move_speed.assert_eq(fx(300));
    let m_dag = s.checkpoint();
    s.hero(db).cast_on(Ab::STARBREAKER, arena_east(250));
    s.advance(250.ms());
    s.observe(db).debuff_immune.assert_true();
    s.observe(db).move_speed.assert_eq(fx(215));
    s.hero(foe).use_item_on("item_dagon", db).until_cast();
    s.hero(db)
        .try_cast_on(Ab::CELESTIAL_HAMMER, arena_east(500))
        .allow_rejected();
    s.advance(200.ms());
    s.observe(db)
        .ability(Ab::CELESTIAL_HAMMER)
        .cooldown
        .assert_eq(Duration::ZERO);
    s.observe_damage_since(m_dag, db)
        .by_item("item_dagon")
        .assert_in(Interval::data(
            "Shard Starbreaker +50% MR reduces Dagon to ~144",
            138..=150,
        ));
}

#[test]
fn starbreaker_non_shard_is_not_interrupted_by_root() {
    // Live Dota 7029: rooting Dawnbreaker mid-Starbreaker does NOT cancel `modifier_dawnbreaker_fire_wreath_caster`.
    let (mut s, [db, foe]) = TestServer::arena([
        Seat::rad(HeroId::DAWNBREAKER)
            .level(10)
            .learn(Ab::STARBREAKER, 4),
        Seat::dire(HeroId::SVEN).level(1).east(350),
    ])
    .night()
    .passive()
    .build();
    s.advance(100.ms());

    // Control: Starbreaker starts `STARBREAKER_CASTER`.
    s.hero(db).cast_on(Ab::STARBREAKER, arena_east(250));
    s.advance(250.ms());
    s.observe(db)
        .has_effect(Ef::STARBREAKER_CASTER)
        .assert_true();

    // Apply Root mid-combo: Starbreaker keeps running.
    s.hero(foe).control(db, ControlKind::Root, 2.s());
    s.advance(200.ms());
    s.observe(db).rooted.assert_true();
    s.observe(db)
        .has_effect(Ef::STARBREAKER_CASTER)
        .assert_true();
    // The rooted combo still ends in its smash: live Dota 7029 lands it 1.1-1.4s after the cast
    // and Sven is still stunned at 1.55s.
    s.advance(1.1.s());
    s.observe(foe).stunned.assert_true();
}

#[test]
fn starbreaker_bkb_damage_no_stun_and_true_strike_through_tinker_laser_blind() {
    // 1. Against BKB-active enemy: Starbreaker deals physical attack damage, smash does NOT stun.
    // 2. Under Tinker Laser (100% blind): Starbreaker instant attacks still land (`true_strike: true`).
    let (mut s, [db, tinker]) = TestServer::arena([
        Seat::rad(HeroId::DAWNBREAKER)
            .level(10)
            .learn(Ab::STARBREAKER, 4),
        Seat::dire(HeroId::TINKER)
            .level(6)
            .east(150)
            .learn(Ab::LASER, 4)
            .items(["item_black_king_bar", "item_heart", "item_heart"]),
    ])
    .night()
    .passive()
    .build();
    s.advance(100.ms());

    // 1. BKB: takes 3 physical hits (~340 dmg on Tinker), NOT stunned by smash.
    s.hero(tinker).use_item("item_black_king_bar").until_cast();
    let m_bkb = s.checkpoint();
    s.hero(db).cast_on(Ab::STARBREAKER, arena_east(150));
    s.advance(1.3.s());
    s.observe(tinker).stunned.assert_false();
    s.observe_damage_since(m_bkb, tinker)
        .assert_in(Interval::data(
            "Starbreaker physical dmg through BKB",
            280..=420,
        ));
    s.wait_status_end(tinker, StatusFlags::DEBUFF_IMMUNE);

    // 2. Blinded by Tinker Laser (100% miss): Starbreaker still hits all 3 attacks!
    s.hero(db).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.hero(tinker)
        .at(arena_east(150))
        .hold()
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(tinker).cast_on(Ab::LASER, db).until_cast();
    s.advance(100.ms());
    let m_blind = s.checkpoint();
    s.hero(db).cast_on(Ab::STARBREAKER, arena_east(150));
    s.advance(1.3.s());
    s.observe_damage_since(m_blind, tinker)
        .assert_in(Interval::data(
            "Starbreaker hits through 100% Laser blind",
            280..=420,
        ));
}

#[test]
fn luminosity_ranks_crit_self_ally_heal_l10r_l20l_bkb_break_and_starbreaker_synergy() {
    // Luminosity: attack_count = 3 (-1 L20L -> 2), crit 125/150/175/200% (+20% L10R -> 220%),
    // heal_pct = 35/40/45/50% of dealt damage (50% to allied heroes in 650u),
    // pierces BKB, suppressed by Break, NOT procced by Manta illusions.
    // Ranged L1 Lina (3.5 armor -> 0.82645 phys mult, 0 innate melee block):
    // L20 DB at Night: STR 25 + 19*3.4 = 89.6 -> 89 -> base dmg 119..123 (avg 121) * 0.82645 = 100.
    //   R4 normal hit: ~100; 4th hit crit (200%): ~200 -> self heal 50% = ~100, ally heal 50% = ~50!
    //   R4 + L10R (220% crit) + L20L (2 stacks -> 3rd hit crits!): ~220 -> self heal ~110, ally heal ~55!
    let (mut s, [db, ally_in, ally_out, foe]) = TestServer::arena([
        Seat::rad(HeroId::DAWNBREAKER)
            .level(20)
            .skills(&[(Ab::LUMINOSITY, 4), (Ab::STARBREAKER, 4)])
            .items(["item_hyperstone", "item_manta"]),
        Seat::rad(HeroId::SVEN)
            .level(1)
            .offset(0, 200)
            .item("item_vitality_booster"),
        Seat::rad(HeroId::SVEN)
            .level(1)
            .offset(750, 200)
            .item("item_vitality_booster"),
        Seat::dire(HeroId::LINA).level(1).east(120).items([
            "item_black_king_bar",
            "item_vitality_booster",
            "item_vitality_booster",
        ]),
    ])
    .night()
    .passive()
    .build();
    s.advance(100.ms());

    // 1. 3 normal hits build 3 stacks (~100 dmg each, 0 ally heal); 4th hit crits (~200) & heals!
    // (Note Manta adds +10 STR -> avg dmg 131 * 0.82645 = 108; crit 200% = ~216, self heal ~108, ally ~54!)
    s.set_hp(db, 400);
    s.set_hp(ally_in, 400);
    s.set_hp(ally_out, 400);
    for _ in 0..3 {
        s.hero(db).attack(foe).until_hit_on(foe);
        s.hero(db).stop();
    }
    let db_hp_pre = s.observe(db).hp;
    let in_hp_pre = s.observe(ally_in).hp;
    let out_hp_pre = s.observe(ally_out).hp;
    let m_crit = s.checkpoint();
    s.hero(db).attack(foe).until_hit_on(foe);
    s.hero(db).stop();
    s.observe_damage_since(m_crit, foe)
        .assert_in(Interval::data(
            "R4 Luminosity 4th hit 200% crit (~216)",
            206..=226,
        ));
    (s.observe(db).hp - db_hp_pre).assert_in(Interval::data(
        "Luminosity self heal 50% of crit (~139 pre-mit)",
        98..=150,
    ));
    (s.observe(ally_in).hp - in_hp_pre).assert_in(Interval::data(
        "Luminosity nearby ally heal 25% of crit (~68)",
        45..=76,
    ));
    (s.observe(ally_out).hp - out_hp_pre).assert_in(Interval::data(
        "Ally at 750u (> 650u) gets 0 Luminosity heal",
        0..=8,
    ));

    // 2. Learn L10R (+20% crit -> 220%) and L20L (-1 attack_count -> 2 stacks, so 3rd hit crits!):
    //    Starbreaker's 3 instant attacks trigger Luminosity crit on the 3rd hit (Smash) through BKB!
    s.hero(db)
        .talent(TalentSlot::of::<1>())
        .talent(TalentSlot::of::<2>())
        .talent(TalentSlot::of::<4>());
    s.hero(foe).refresh_hero(true, true);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.set_hp(ally_in, 400);
    s.advance(100.ms());
    let in_hp_bkb = s.observe(ally_in).hp;
    s.hero(db).cast_on(Ab::STARBREAKER, arena_east(120));
    s.advance(1.3.s());
    // Starbreaker 3rd hit (+65 bonus dmg -> (131+65)*2.2*0.82645 = ~356 crit -> ally heal ~89..110!)
    (s.observe(ally_in).hp - in_hp_bkb).assert_in(Interval::data(
        "Starbreaker 3rd hit triggers L10R+L20L Luminosity crit & ally heal through BKB",
        70..=125,
    ));
    s.wait_status_end(foe, StatusFlags::DEBUFF_IMMUNE);

    // 3. Break suppresses Luminosity crit & heal!
    s.hero(foe)
        .at(arena_east(120))
        .hold()
        .refresh_hero(true, true);
    s.hero(foe).control(db, ControlKind::Break, 5.s());
    s.advance(100.ms());
    s.set_hp(ally_in, 400);
    let in_hp_brk = s.observe(ally_in).hp;
    for _ in 0..3 {
        let mk = s.checkpoint();
        s.hero(db).attack(foe).until_hit_on(foe);
        s.hero(db).stop();
        s.observe_damage_since(mk, foe).assert_in(Interval::data(
            "Broken DB cannot crit with Luminosity (~108)",
            100..=116,
        ));
    }
    (s.observe(ally_in).hp - in_hp_brk).assert_in(Interval::data(
        "Broken DB triggers 0 Luminosity ally heal",
        0..=15,
    ));
}

#[test]
fn luminosity_heals_from_post_armor_damage_not_pre_armor() {
    // Live Dota 7029: Luminosity lifesteal/heal scales from POST-armor physical damage dealt.
    // On a 33.5-armor L1 Lina (3x Platemail -> 0.332 phys mult), L20 DB at Night (121 avg dmg)
    // lands a 200% R4 crit for ~80 post-armor damage -> heals nearby ally for ~21 HP (25% of 80).
    // 25% of the 242 before armor would be 63.
    let (mut s, [db, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::DAWNBREAKER)
            .level(20)
            .learn(Ab::LUMINOSITY, 4)
            .item("item_hyperstone"),
        Seat::rad(HeroId::SVEN)
            .level(1)
            .offset(0, 200)
            .item("item_vitality_booster"),
        Seat::dire(HeroId::LINA).level(1).east(120).items([
            "item_platemail",
            "item_platemail",
            "item_platemail",
            "item_vitality_booster",
        ]),
    ])
    .night()
    .passive()
    .build();
    s.advance(100.ms());

    for _ in 0..3 {
        s.hero(db).attack(foe).until_hit_on(foe);
        s.hero(db).stop();
    }
    s.set_hp(ally, 300);
    s.advance(100.ms());
    let ally_hp0 = s.observe(ally).hp;
    let mk = s.checkpoint();
    s.hero(db).attack(foe).until_hit_on(foe);
    s.hero(db).stop();
    // Control: post-armor crit damage on 33.5-armor Lina is ~80.
    s.observe_damage_since(mk, foe).assert_in(Interval::data(
        "Control: 200% crit on 33.5 armor = ~80 post-armor",
        72..=88,
    ));
    // The ally heals 21-22 HP (25% of the 80-81 post-armor crit + ~1 regen).
    (s.observe(ally).hp - ally_hp0).assert_in(Interval::data(
        "Luminosity ally heal = 25% of post-armor crit (72..=88 -> 18..=22) + 0..=2 regen",
        18..=24,
    ));
}

#[test]
fn luminosity_creep_heal_is_60pct_not_40pct() {
    // Live Dota 7029: KV `heal_from_creeps: 40` is a 40% reduction (= 60% heal on creeps).
    // L20 DB at Night + Sacred Relic (+55 dmg -> 174..178 avg 176 dmg) builds 3 stacks on Lina, then
    // lands 4th R4 200% crit on a 2-armor (0.8929) Dire melee creep (~314 post-armor, 352 pre-armor):
    //   - Live Dota 7029: 311 * 50% * 60% = 93 + ~7 regen = 100 self HP, 48 ally HP.
    let (mut s, [db, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::DAWNBREAKER)
            .level(20)
            .learn(Ab::LUMINOSITY, 4)
            .items(["item_relic", "item_hyperstone"]),
        Seat::rad(HeroId::SVEN)
            .level(1)
            .offset(0, 200)
            .item("item_vitality_booster"),
        Seat::dire(HeroId::LINA)
            .level(1)
            .east(120)
            .items(["item_vitality_booster", "item_vitality_booster"]),
    ])
    .night()
    .passive()
    .build();
    let creep = s.spawn_demo_melee_creep(db, Team::Dire, arena_offset(0, -140));
    s.unit(creep).hold();
    s.advance(100.ms());

    for _ in 0..3 {
        s.hero(db).attack(foe).until_hit_on(foe);
        s.hero(db).stop();
    }
    s.set_hp(db, 400);
    s.set_hp(ally, 400);
    s.advance(100.ms());
    let db_hp0 = s.observe(db).hp;
    let ally_hp0 = s.observe(ally).hp;
    let mk = s.checkpoint();
    s.hero(db).attack(creep).until_hit_on(creep);
    s.hero(db).stop();

    // Control: 200% crit on 2-armor melee creep = ~314 damage.
    s.observe_damage_since(mk, creep).assert_in(Interval::data(
        "Control: R4 200% crit on 2-armor melee creep = ~314",
        306..=324,
    ));
    // Live Dota 7029 heals self 100 HP (50% * 60% of the 311 post-armor crit + ~7 regen) and the
    // ally 48 HP (25% * 60% + ~1 regen). The bounds also exclude
    // 60% of the 352 pre-armor crit (105.6 + regen), so only the creep factor is asserted here.
    (s.observe(db).hp - db_hp0).assert_in(Interval::data(
        "Luminosity creep self-heal 30% of post-armor crit (306..=324 -> 92..=98) + 5..=8 regen",
        97..=106,
    ));
    (s.observe(ally).hp - ally_hp0).assert_in(Interval::data(
        "Luminosity creep ally-heal 15% of post-armor crit (306..=324 -> 46..=49) + 0..=2 regen",
        46..=51,
    ));
}

/// Dawnbreaker with Starbreaker and Luminosity beside one or two Linas, once Break of Dawn has
/// settled to the night.
fn starbreaker_among(second_lina_at: dotaoss_proto::Vec2) -> (TestServer, [SeatHandle; 3]) {
    let lina = || {
        Seat::dire(HeroId::LINA)
            .level(1)
            .items(["item_heart", "item_heart"])
    };
    let (mut s, heroes) = TestServer::arena([
        Seat::rad(HeroId::DAWNBREAKER)
            .level(25)
            .skills(&[(Ab::STARBREAKER, 4), (Ab::LUMINOSITY, 4)]),
        lina().east(160),
        lina().at(second_lina_at),
    ])
    .night()
    .passive()
    .build();
    s.advance(3.s());
    (s, heroes)
}

#[test]
fn starbreaker_strikes_at_once_and_every_055_s_after() {
    // Build 7029: three strikes over the 1.1 s of the combo. Live they land 0.03, 0.6 and 1.17 s
    // after the cast, one at its start and one at its end; in dotaoss 0.4, 0.77 and 1.13 s after.
    // L25 Dawnbreaker by night: 136 to 140 and 65 of a strike, through 3.5 armor: 166 to 170.
    let (mut s, [db, lina, _]) = starbreaker_among(arena_east(3000));
    let strikes = |n: i32| Interval::data("strikes of 201..=205 * 0.8264", n * 166..=n * 170);
    let start = s.checkpoint();
    s.hero(db)
        .cast_on(Ab::STARBREAKER, arena_east(400))
        .until_cast();
    s.advance(200.ms());
    s.observe_damage_since(start, lina).assert_in(strikes(1));
    s.advance(500.ms());
    s.observe_damage_since(start, lina).assert_in(strikes(2));
    // Control: the combo ends with its third strike in both engines.
    s.advance(700.ms());
    s.observe_damage_since(start, lina).assert_in(strikes(3));
}

#[test]
fn starbreaker_strikes_are_its_own_damage() {
    let (mut s, [db, lina, _]) = starbreaker_among(arena_east(3000));
    let start = s.checkpoint();
    s.hero(db).cast_on(Ab::STARBREAKER, arena_east(400));
    s.advance(2.s());
    let three_strikes = || Interval::data("three of 201..=205 * 0.8264", 498..=510);
    // Control: all three landed.
    s.observe_damage_since(start, lina)
        .total()
        .assert_in(three_strikes());
    // Live: three hits of `dawnbreaker_fire_wreath`. dotaoss: 0 of it, three of an attack.
    s.observe_damage_since(start, lina)
        .by_ability(Ab::STARBREAKER)
        .assert_in(three_strikes());
}

#[test]
fn starbreaker_through_two_enemies_counts_three_strikes_of_luminosity() {
    // Luminosity makes the attack after three critical. Live, `modifier_dawnbreaker_luminosity`
    // counts 1, 2 and 3 over one Starbreaker however many it hits, and the next attack is the
    // critical one. dotaoss counts two a strike when two enemies stand in it, spends the
    // critical strike inside the combo, and the next attack is a plain one.
    let critical = || Interval::data("twice 136..=140, through 3.5 armor", 224..=232);
    let (mut s, [db, near, other]) = starbreaker_among(arena_offset(160, 900));
    let next_attack = |s: &mut TestServer| {
        s.hero(db).cast_on(Ab::STARBREAKER, arena_east(400));
        s.advance(2.s());
        s.hero(db).at(ARENA_WEST);
        let attack = s.checkpoint();
        s.hero(db).attack(near).until_hit_on(near);
        let dealt = s.observe_damage_since(attack, near).total();
        s.hero(db).stop().refresh_hero(true, true);
        s.advance(500.ms());
        dealt
    };
    // Control: with one enemy in reach the attack after the combo is critical in both.
    next_attack(&mut s).assert_in(critical());
    s.hero(other).at(arena_offset(160, 120));
    next_attack(&mut s).assert_in(critical());
}

#[test]
fn starbreaker_shard_is_interrupted_by_bkb_piercing_stun() {
    // Aghanim's Shard grants Starbreaker Debuff Immunity, blocking non-piercing stuns (Lion
    // Earth Spike), but a BKB-piercing stun (Beastmaster Primal Roar) cancels the combo mid-swing
    // so the final Smash never lands.
    let (mut s, [db, lion, bm]) = TestServer::arena([
        Seat::rad(HeroId::DAWNBREAKER)
            .level(18)
            .shard()
            .learn(Ab::STARBREAKER, 4),
        Seat::dire(HeroId::LION)
            .level(18)
            .east(260)
            .learn(Ab::EARTH_SPIKE, 4)
            .items(["item_heart"; 2]),
        Seat::dire(HeroId::BEASTMASTER)
            .level(18)
            .offset(0, 260)
            .learn(Ab::PRIMAL_ROAR, 3)
            .items(["item_heart"; 2]),
    ])
    .night()
    .passive()
    .build();
    s.advance(100.ms());

    // Control: non-piercing Earth Spike does not interrupt Shard Starbreaker; Smash stuns Lion.
    s.hero(db).cast_on(Ab::STARBREAKER, arena_east(260));
    s.advance(150.ms());
    s.hero(lion).cast_on(Ab::EARTH_SPIKE, db).until_cast();
    s.advance(1.2.s());
    s.observe(lion).stunned.assert_true();

    // Wait for cooldown/stun cleanup, then cast Shard Starbreaker north toward Beastmaster
    // and interrupt it mid-combo with BKB-piercing Primal Roar.
    s.advance(2.0.s());
    s.hero(db).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.hero(bm).refresh_hero(true, true);
    s.advance(100.ms());

    s.hero(db).cast_on(Ab::STARBREAKER, arena_offset(0, 260));
    s.advance(150.ms());
    s.hero(bm).cast_on(Ab::PRIMAL_ROAR, db).until_cast();
    s.advance(1.1.s());
    s.observe(db).stunned.assert_true();
    s.observe(bm).stunned.assert_false();
}

#[test]
fn starbreaker_shard_advances_forward_without_move_order() {
    // Aghanim's Shard lets Dawnbreaker steer Starbreaker, but without an overriding move order
    // she still advances forward along the cast vector (~236u at 215 MS over 1.1s), just like
    // non-Shard Starbreaker.
    let (mut s, [db, _foe]) = TestServer::arena([
        Seat::rad(HeroId::DAWNBREAKER)
            .level(18)
            .learn(Ab::STARBREAKER, 4),
        Seat::dire(HeroId::AXE).east(1200),
    ])
    .night()
    .passive()
    .build();
    s.advance(100.ms());

    // Control: non-Shard Starbreaker cast east without a move order advances ~236u east.
    s.hero(db).cast_on(Ab::STARBREAKER, arena_east(400));
    s.advance(1.3.s());
    s.observe(db).pos.assert_within(
        arena_east(236),
        Interval::data("1.1s at 215 MS (~236u) along cast vector", fx(0)..=fx(40)),
    );

    // Grant Aghanim's Shard, reset, and cast Starbreaker east with no move order: she still
    // advances forward (~236u east) instead of standing stationary at the cast point.
    s.advance(1.0.s());
    s.hero(db)
        .shard()
        .at(ARENA_WEST)
        .hold()
        .refresh_hero(true, true);
    s.advance(100.ms());

    s.hero(db).cast_on(Ab::STARBREAKER, arena_east(400));
    s.advance(1.3.s());
    s.observe(db).pos.assert_within(
        arena_east(236),
        Interval::data(
            "Shard Starbreaker still advances ~236u without a move order",
            fx(0)..=fx(40),
        ),
    );
}

/// Dota ends Starbreaker as its caster is hexed: the blows still to come are lost.
#[test]
#[ignore = "pv3 RED: Starbreaker goes on through a hex"]
fn starbreaker_ends_when_dawnbreaker_is_hexed() {
    let (mut s, [dawn, lion]) = TestServer::arena([
        Seat::rad(HeroId::DAWNBREAKER)
            .level(10)
            .learn(Ab::STARBREAKER, 4),
        Seat::dire(HeroId::LION)
            .east(200)
            .level(20)
            .item("item_sheepstick"),
    ])
    .passive()
    .build();
    s.hero(dawn)
        .cast_on(Ab::STARBREAKER, arena_east(200))
        .until_cast();
    s.hero(lion)
        .use_item_on("item_sheepstick", dawn)
        .until_cast();
    s.observe(dawn).hexed.assert_true();
    s.advance(100.ms());
    let mark = s.checkpoint();
    s.advance(1500.ms());
    s.observe_damage_since(mark, lion)
        .by_ability(Ab::STARBREAKER)
        .assert_eq(0);
    s.observe(lion).stunned.assert_false();
}

/// Calls Lone Druid's bear, disarmed, to `at`.
fn bear_at(s: &mut TestServer, druid: SeatHandle, at: dotaoss_proto::Vec2) -> UnitHandle {
    s.hero(druid).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.summoned(druid, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0);
    s.unit(bear).disarm_self(60.s());
    s.unit(bear).at(at).hold();
    bear
}

/// Dota takes the creeps' share off Luminosity's heal for creeps alone: a Spirit Bear mends her
/// as a hero does, by half of the crit's 119 to 134 and not by three tenths of it.
#[test]
#[ignore = "pv3 RED: a Spirit Bear mends Dawnbreaker as little as a creep"]
fn luminosity_heals_in_full_from_a_spirit_bear() {
    let (mut s, [dawn, druid]) = TestServer::arena([
        Seat::rad(HeroId::DAWNBREAKER)
            .level(10)
            .learn(Ab::LUMINOSITY, 4)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LONE_DRUID).east(700).level(10).passive(),
    ])
    .night()
    .build();
    let bear = bear_at(&mut s, druid, arena_offset(0, 150));
    for _ in 0..3 {
        s.hero(dawn).attack(bear).until_hit_on(bear);
    }
    s.observe(dawn)
        .has_effect(Ef::LUMINOSITY_BUFF)
        .assert_true();
    s.set_hp(dawn, 100);
    s.hero(dawn).attack(bear).until_hit_on(bear);
    s.hero(dawn).stop();
    s.observe(dawn).hp.assert_in(Interval::data(
        "100, half of 119 to 134 and up to 9 of regen",
        159..=176,
    ));
}

/// Tooltip: Cleave does not work with this ability.
#[test]
#[ignore = "pv3 RED: Starbreaker's blows cleave with a Battle Fury"]
fn starbreaker_does_not_cleave_with_a_battle_fury() {
    let (mut s, [dawn, foe, beside]) = TestServer::arena([
        Seat::rad(HeroId::DAWNBREAKER)
            .level(10)
            .learn(Ab::STARBREAKER, 1)
            .item("item_bfury"),
        Seat::dire(HeroId::CENTAUR).east(200).level(30),
        Seat::dire(HeroId::SVEN).offset(330, 60).level(30),
    ])
    .passive()
    .build();
    let mark = s.checkpoint();
    s.hero(dawn)
        .cast_on(Ab::STARBREAKER, arena_east(200))
        .until_cast();
    s.advance(1500.ms());
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::STARBREAKER)
        .assert_gt(0);
    for victim in [foe, beside] {
        s.observe_damage_since(mark, victim)
            .by_item("item_bfury")
            .assert_eq(0);
    }
}

/// Luminosity mends a Spirit Bear near Dawnbreaker as it mends the heroes there: by half of what
/// it heals her for. A lane creep beside them gets nothing.
#[test]
#[ignore = "pv3 RED: Luminosity passes an allied Spirit Bear by"]
fn luminosity_heals_an_allied_spirit_bear() {
    let (mut s, [dawn, druid, foe]) = TestServer::arena([
        Seat::rad(HeroId::DAWNBREAKER)
            .level(10)
            .learn(Ab::LUMINOSITY, 4)
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::LONE_DRUID)
            .offset(0, 250)
            .level(10)
            .passive(),
        Seat::dire(HeroId::CENTAUR).east(130).level(30).passive(),
    ])
    .night()
    .build();
    let bear = bear_at(&mut s, druid, arena_offset(-200, 150));
    for _ in 0..3 {
        s.hero(dawn).attack(foe).until_hit_on(foe);
    }
    s.hero(dawn).stop();
    s.observe(dawn)
        .has_effect(Ef::LUMINOSITY_BUFF)
        .assert_true();
    s.set_hp(bear, 100);
    s.set_hp(druid, 100);
    s.hero(dawn).attack(foe).until_hit_on(foe);
    s.hero(dawn).stop();
    s.observe(druid)
        .hp
        .assert_in(Interval::data("a hero beside her is healed", 125..=150));
    s.observe(bear)
        .hp
        .assert_in(Interval::data("and so is the bear", 125..=150));
}
