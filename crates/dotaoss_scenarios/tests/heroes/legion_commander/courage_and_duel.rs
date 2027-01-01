//! Moment of Courage (`legion_commander_moment_of_courage`) and
//! Duel (`legion_commander_duel`) tests (7.42a build 7029).

use dotaoss_proto::{
    AbilityId as Ab, CooldownView, EffectId as Ef, HeroId, ItemId, TalentSlot, Team,
};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::spirit_bear_at;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, item};

use super::fx;

#[test]
fn moment_of_courage_waits_for_attack_lifesteal_no_holy_locket_l20l_l25r_and_break() {
    // Moment of Courage:
    // - Does NOT proc while LC is idle!
    // - R4 procs on 4th incoming attack (L20L Slot 4 -> 3rd attack) with 85% lifesteal (NOT amped by Holy Locket!).
    // - L25R (Slot 7) adds 180% crit on MoC counterattack.
    // - Break disables MoC.
    let (mut s, [lc, foe]) = TestServer::arena([
        Seat::rad(HeroId::LEGION_COMMANDER)
            .level(20)
            .learn(Ab::MOMENT_OF_COURAGE, 4)
            .item(ItemId::HOLY_LOCKET)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::SNIPER)
            .east(120)
            .level(15)
            .item("item_hyperstone")
            .item("item_hyperstone")
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. Idle LC does NOT proc Moment of Courage even after 5+ enemy attacks!
    s.hero(foe).attack(lc);
    s.advance(2.5.s());
    s.hero(foe).stop();
    s.observe(lc)
        .has_effect(Ef::MOMENT_OF_COURAGE_LIFESTEAL)
        .assert_false();
    s.observe(lc)
        .ability(Ab::MOMENT_OF_COURAGE)
        .cooldown
        .assert_eq(0.ms());

    // 2. Active attacking LC procs Moment of Courage -> deals extra counterattack damage and goes on 0.3s CD!
    s.hero(lc).attack(foe);
    s.hero(foe).attack(lc);
    let m_moc = s.checkpoint();
    s.advance(2.6.s());
    s.hero(lc).stop();
    s.hero(foe).stop();
    // Over 2.6s, Sniper lands >= 4 attacks so MoC procs counterattack(s): LC deals >= 250 total attack damage!
    s.observe_damage_since(m_moc, foe)
        .total()
        .assert_in(Interval::data(
            "Active LC with MoC deals normal + counterattack hits",
            250..=1400,
        ));

    // 3. Under Break, LC takes 5+ hits while attacking foe and Moment of Courage NEVER triggers (CD stays 0)!
    s.advance(1.s());
    s.apply_silver_edge_break(lc);
    s.observe(lc).broken.assert_true();
    s.hero(lc).attack(foe);
    s.hero(foe).attack(lc);
    s.advance(2.5.s());
    s.hero(lc).stop();
    s.hero(foe).stop();
    s.observe(lc)
        .has_effect(Ef::MOMENT_OF_COURAGE_LIFESTEAL)
        .assert_false();
    s.observe(lc)
        .ability(Ab::MOMENT_OF_COURAGE)
        .cooldown
        .assert_eq(0.ms());
}

#[test]
fn moment_of_courage_ignores_blinded_missed_attacks_and_counts_landed_hits() {
    // Attacks that miss draw no strike of Moment of Courage: under Tinker's Laser (100 % miss)
    // Legion Commander deals her own two blows (~146) and no more. Attacks that hit do draw it.
    let (mut s, [lc, tinker, sniper]) = TestServer::arena([
        Seat::rad(HeroId::LEGION_COMMANDER)
            .level(10)
            .learn(Ab::MOMENT_OF_COURAGE, 4)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::TINKER)
            .offset(0, 180)
            .level(10)
            .learn(Ab::LASER, 4)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::SNIPER)
            .east(120)
            .level(15)
            .item("item_hyperstone")
            .item("item_hyperstone")
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. Blind Sniper 100% with Tinker Laser (3s blind): Sniper misses all attacks (0 dmg to LC),
    // MoC never triggers -> LC deals ONLY 2 normal swings (~146 dmg)!
    s.hero(tinker)
        .cast_on(Ab::LASER, sniper)
        .until_damage_on(sniper);
    s.hero(lc).attack(sniper);
    s.hero(sniper).attack(lc);
    let m_blind = s.checkpoint();
    s.advance(2.6.s());
    s.hero(lc).stop();
    s.hero(sniper).stop();
    s.observe_damage_since(m_blind, lc).total().assert_eq(0);
    s.observe_damage_since(m_blind, sniper)
        .total()
        .assert_in(Interval::data(
            "Blinded Sniper: 0 MoC procs, only 2 normal LC swings (~146)",
            130..=170,
        ));

    // 2. Positive control after Laser blind expires: unblinded Sniper lands attacks -> MoC triggers!
    s.advance(1.5.s());
    s.hero(lc).attack(sniper);
    s.hero(sniper).attack(lc);
    let m_hit = s.checkpoint();
    s.advance(2.6.s());
    s.hero(lc).stop();
    s.hero(sniper).stop();
    s.observe_damage_since(m_hit, sniper)
        .total()
        .assert_in(Interval::data(
            "Unblinded control: MoC procs on landed attacks (>= 200)",
            200..=600,
        ));
}

#[test]
fn moment_of_courage_l20l_three_hit_and_l25r_crit_counterattack() {
    // 1-on-1 R3 Duel (5.0s) with L20L (-1 trigger: 4 -> 3) + L25R (180% crit) vs fast-attacking Sniper:
    // - Control under Break (first 3.5s): 0 MoC procs (~350..490 dmg from 3-4 normal swings).
    // - After Break expires, fresh Duel over 4.0s with MoC active: 4 normal swings (~484) + critted
    //   MoC counterattacks -> >= 750 damage!
    let (mut s, [lc, sniper]) = TestServer::arena([
        Seat::rad(HeroId::LEGION_COMMANDER)
            .level(25)
            .learn(Ab::MOMENT_OF_COURAGE, 4)
            .learn(Ab::DUEL, 3)
            .talent(TalentSlot::of::<4>()) // -1 Moment of Courage trigger attack (4 -> 3)
            .talent(TalentSlot::of::<7>()) // Moment of Courage 180% crit
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::SNIPER)
            .east(120)
            .level(15)
            .item("item_hyperstone")
            .item("item_hyperstone")
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. Control under Break (4.0s): Duel for 3.5s with MoC broken -> only 3..4 normal swings (~360..490).
    s.apply_silver_edge_break(lc);
    s.observe(lc).broken.assert_true();
    let m_brk = s.checkpoint();
    s.hero(lc)
        .cast_on(Ab::DUEL, sniper)
        .until_effect(sniper, Ef::DUEL);
    s.advance(3.5.s());
    s.observe_damage_since(m_brk, sniper)
        .total()
        .assert_in(Interval::data(
            "Broken LC in Duel (3.5s): 3-4 normal swings, 0 MoC procs",
            340..=510,
        ));

    // Wait for Duel + Break to finish, refresh, heal Sniper, then Duel with MoC + L20L + L25R active!
    s.advance(2.5.s());
    s.observe(lc).broken.assert_false();
    s.hero(lc).refresh();
    s.hero(sniper).refresh();
    let m_moc = s.checkpoint();
    s.hero(lc)
        .cast_on(Ab::DUEL, sniper)
        .until_effect(sniper, Ef::DUEL);
    s.advance(4.s());
    s.observe_damage_since(m_moc, sniper)
        .total()
        .assert_in(Interval::data(
            "1-on-1 Duel with L20L (3-hit) + L25R (180% crit) MoC over 4.0s (>= 750 dmg)",
            750..=2000,
        ));
}

#[test]
fn moment_of_courage_counterattacks_duel_target_not_third_party_attacker() {
    // In Dota 7.42a, Moment of Courage grants LC a +1000 AS lifesteal buff for her next strike on
    // HER CURRENT TARGET (Duel opponent sniper1); a third-party enemy (sniper2 at (120, 120)) hitting
    // LC builds MoC stacks and procs counterattacks against sniper1, NEVER dealing damage to sniper2!
    let (mut s, [lc, sniper1, sniper2]) = TestServer::arena([
        Seat::rad(HeroId::LEGION_COMMANDER)
            .level(25)
            .learn(Ab::MOMENT_OF_COURAGE, 4)
            .learn(Ab::DUEL, 3)
            .talent(TalentSlot::of::<4>()) // -1 trigger (3 attacks)
            .talent(TalentSlot::of::<7>()) // 180% crit
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::SNIPER)
            .east(120)
            .level(15)
            .item("item_hyperstone")
            .item("item_hyperstone")
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::SNIPER)
            .offset(120, 120)
            .level(15)
            .item("item_hyperstone")
            .item("item_hyperstone")
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Control: both Snipers land attacks on LC (> 400 dmg); during Duel against sniper1, LC directs
    // ALL counterattacks at sniper1 (>= 800 dmg) and deals 0 damage to third-party sniper2!
    let m = s.checkpoint();
    s.hero(lc)
        .cast_on(Ab::DUEL, sniper1)
        .until_effect(sniper1, Ef::DUEL);
    s.hero(sniper2).attack(lc);
    s.advance(4.s());
    s.hero(sniper2).stop();
    s.observe_damage_since(m, lc)
        .total()
        .assert_in(Interval::data(
            "Both Snipers hit LC during 4.0s Duel",
            400..=1200,
        ));
    s.observe_damage_since(m, sniper2).total().assert_eq(0);
    s.observe_damage_since(m, sniper1)
        .total()
        .assert_in(Interval::data(
            "Duel target sniper1 takes normal + all MoC crits (>= 800 dmg)",
            800..=2500,
        ));
}

#[test]
fn duel_ranks_flags_bkb_oo_pta_scepter_l20r_l25l_and_linkens() {
    // Ranks 1..=3: CD [60, 55, 50]s, duration [4, 4.5, 5]s, reward [+10, +20, +30] permanent dmg.
    // Pierces BKB; LC is phased+muted (NOT taunted/silenced), foe is phased+muted+taunted+silenced.
    // Both Overwhelming Odds AND Press the Attack ARE castable during Duel!
    // Scepter casts Press the Attack on victory; L25L (Slot 6) reduces Duel CD by 25s on victory.
    // L20R (Slot 5) adds +0.75s Duel duration (5.75s at R3). Linken's Sphere blocks Duel.
    let (mut s, [lc, foe_link, foe_win, bkb_foe]) = TestServer::arena([
        Seat::rad(HeroId::LEGION_COMMANDER)
            .level(25)
            .learn(Ab::OVERWHELMING_ODDS, 4)
            .learn(Ab::PRESS_THE_ATTACK, 4)
            .learn(Ab::DUEL, 3)
            .scepter()
            .talent(TalentSlot::of::<5>()) // +0.75s Duel duration
            .talent(TalentSlot::of::<6>()) // -25s Duel CD on victory
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(140)
            .item(ItemId::LINKENS_SPHERE)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .offset(140, -100)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::SVEN)
            .offset(140, 120)
            .level(20)
            .item("item_black_king_bar")
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. Linken's Sphere blocks Duel!
    s.hero(lc).cast_on(Ab::DUEL, foe_link).until_cast();
    s.advance(100.ms());
    s.observe(lc).has_effect(Ef::DUEL).assert_false();
    s.observe(foe_link).has_effect(Ef::DUEL).assert_false();

    // 2. Duel pierces BKB on bkb_foe; check exact status flags + OO & PtA castable during Duel!
    s.hero(lc).refresh();
    s.hero(bkb_foe).use_item("item_black_king_bar").until_cast();
    s.hero(lc)
        .cast_on(Ab::DUEL, bkb_foe)
        .until_effect(bkb_foe, Ef::DUEL);
    s.observe(lc).phased.assert_true();
    s.observe(lc).muted.assert_true();
    s.observe(lc).taunted.assert_false();
    s.observe(lc).silenced.assert_false();
    s.observe(bkb_foe).phased.assert_true();
    s.observe(bkb_foe).muted.assert_true();
    s.observe(bkb_foe).taunted.assert_true();
    s.observe(bkb_foe).silenced.assert_true();

    // Cast Overwhelming Odds (0.3s) AND Press the Attack (0.2s) mid-Duel (~0.6s elapsed)!
    s.hero(lc)
        .cast(Ab::OVERWHELMING_ODDS)
        .until_effect(lc, Ef::OVERWHELMING_ODDS);
    s.hero(lc)
        .cast_on(Ab::PRESS_THE_ATTACK, lc)
        .until_effect(lc, Ef::PRESS_THE_ATTACK);

    // L20R +0.75s duration -> R3 Duel lasts 5.75s: ~0.6s already elapsed, +4.6s = ~5.2s (past bare 5.0s, still active!),
    // gone by +1.0s (~6.2s)!
    s.advance(4.6.s());
    s.observe(bkb_foe).has_effect(Ef::DUEL).assert_true();
    s.advance(1.0.s());
    s.observe(bkb_foe).has_effect(Ef::DUEL).assert_false();

    // 3. Duel victory on low-HP foe_win: +30 perm damage (L25 base 127 -> 157), Scepter PtA, L25L -25s CD (~24s left)!
    s.hero(lc).refresh();
    s.set_hp(foe_win, 1);
    s.observe(lc).attack_damage.assert_eq(127);
    s.hero(lc)
        .cast_on(Ab::DUEL, foe_win)
        .until_effect(lc, Ef::DUEL_DAMAGE_BOOST);
    s.advance(100.ms());
    s.observe(foe_win).alive.assert_false();
    s.observe(lc).has_effect(Ef::DUEL).assert_false();
    s.observe(lc).has_effect(Ef::PRESS_THE_ATTACK).assert_true();
    s.observe(lc).attack_damage.assert_eq(157);
    // R3 CD 50s - 25s L25L = ~25s remaining!
    s.observe(lc)
        .ability(Ab::DUEL)
        .cooldown
        .assert_in(Interval::data(
            "R3 Duel 50s - 25s L25L victory reduction",
            22.s()..=26.s(),
        ));
}

#[test]
fn duel_status_resistance_force_staff_blocked_and_bkb_tp_interrupt() {
    // 1. Target Status Resistance (SB Bulldoze 70% SR) shortens R1 Duel (4.0s -> 1.2s) for BOTH duelists;
    //    Caster Status Resistance (Sange & Yasha 16% on LC) does NOT shorten Duel!
    // 2. Allied Force Staff on LC during Duel is blocked!
    // 3. Duel interrupts enemy TP Scroll channel THROUGH BKB!
    let (mut s, [lc, ally_fs, sb_sr, tp_foe]) = TestServer::arena([
        Seat::rad(HeroId::LEGION_COMMANDER)
            .level(6)
            .learn(Ab::DUEL, 1)
            .item(ItemId::SANGE_AND_YASHA)
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::LION)
            .east(-150)
            .item(ItemId::FORCE_STAFF)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::SPIRIT_BREAKER)
            .east(140)
            .level(10)
            .learn(Ab::BULLDOZE, 4)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .offset(140, 120)
            .item("item_black_king_bar")
            .item(ItemId::TOWN_PORTAL_SCROLL)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();
    let dire_fountain = s.fountain_pos(Team::Dire);

    // 1. Target 70% Status Resistance (R4 Bulldoze) shortens R1 Duel 4.0s -> 1.2s for BOTH!
    s.hero(sb_sr)
        .cast(Ab::BULLDOZE)
        .until_effect(sb_sr, Ef::BULLDOZE);
    s.hero(lc)
        .cast_on(Ab::DUEL, sb_sr)
        .until_effect(sb_sr, Ef::DUEL);
    s.advance(1.6.s());
    s.observe(sb_sr).has_effect(Ef::DUEL).assert_false();
    s.observe(lc).has_effect(Ef::DUEL).assert_false();

    // 2. Caster Sange & Yasha (16% SR -> would be 3.36s if applied) is IGNORED -> R1 Duel lasts full 4.0s!
    //    Also Force Staff on LC during Duel does NOT push LC, AND Duel cancels BKB'd enemy's TP Scroll!
    s.hero(lc).refresh();
    s.hero(tp_foe).use_item("item_black_king_bar").until_cast();
    s.hero(tp_foe)
        .refresh_hero(true, false)
        .use_item_on(ItemId::TOWN_PORTAL_SCROLL, dire_fountain);
    s.advance(500.ms());
    s.hero(lc)
        .cast_on(Ab::DUEL, tp_foe)
        .until_effect(tp_foe, Ef::DUEL);
    // Allied Force Staff is blocked during Duel!
    s.hero(ally_fs).use_item_on(ItemId::FORCE_STAFF, lc);
    s.advance(700.ms());
    s.observe(lc).pos.assert_within(
        ARENA_WEST,
        Interval::data("Force Staff blocked on LC during Duel", fx(0)..=fx(120)),
    );
    // At 3.6s into R1 Duel (past 3.36s if caster SR applied!): Duel STILL active!
    s.advance(2.9.s());
    s.observe(tp_foe).has_effect(Ef::DUEL).assert_true();
    s.observe(lc).has_effect(Ef::DUEL).assert_true();
    // TP Scroll was cancelled by Duel (tp_foe still in arena, NOT at Dire fountain)!
    s.observe(tp_foe)
        .pos
        .assert_outside(dire_fountain, fx(2000));
}

#[test]
fn duel_aegis_denies_victory_and_enemy_winner_gains_duel_damage() {
    // 1. Killing an Aegis holder during Duel triggers Aegis reincarnation — MUST NOT grant Duel victory damage!
    // 2. If LC dies during Duel, the surviving enemy hero wins the +30 permanent Duel damage!
    let (mut s, [lc, foe_aegis, foe_winner]) = TestServer::arena([
        Seat::rad(HeroId::LEGION_COMMANDER)
            .level(18)
            .learn(Ab::DUEL, 3)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(120)
            .item(ItemId::AEGIS)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .offset(120, 120)
            .held()
            .no_auto_attack(),
    ])
    .build();

    // L18 LC base avg damage = 35 + 72 = 107.
    s.observe(lc).attack_damage.assert_eq(107);

    // 1. Kill Aegis holder during Duel: Duel ends WITHOUT awarding +30 Duel damage!
    s.set_hp(foe_aegis, 1);
    s.hero(lc).cast_on(Ab::DUEL, foe_aegis).until_cast();
    s.advance(1.5.s());
    s.observe(lc)
        .has_effect(Ef::DUEL_DAMAGE_BOOST)
        .assert_false();
    s.observe(lc).attack_damage.assert_eq(107);

    // 2. Enemy L1 Lion kills low-HP L18 LC during Duel -> Lion levels to L5 (+14 INT) and gains +30 Duel dmg (51 + 14 + 30 = 95)!
    s.hero(lc).refresh();
    s.set_hp(lc, 1);
    s.hero(lc)
        .cast_on(Ab::DUEL, foe_winner)
        .until_effect(foe_winner, Ef::DUEL_DAMAGE_BOOST);
    s.advance(100.ms());
    s.observe(lc).alive.assert_false();
    s.observe(foe_winner)
        .has_effect(Ef::DUEL_DAMAGE_BOOST)
        .assert_true();
    s.observe(foe_winner).attack_damage.assert_eq(95);
}

#[test]
fn duel_manta_illusion_inherits_permanent_duel_damage() {
    // On live Dota 7029, `modifier_legion_commander_duel_damage_boost` has AllowIllusionDuplicate=true,
    // so LC's Manta illusions show the +30 Duel bonus damage (117 -> 147) like LC herself. What they
    // deal is their base damage, as with every bonus.
    let (mut s, [lc, foe_real]) = TestServer::arena([
        Seat::rad(HeroId::LEGION_COMMANDER)
            .level(18)
            .learn(Ab::DUEL, 3)
            .item("item_manta")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION).east(120).held().no_auto_attack(),
    ])
    .build();

    // L18 LC + Manta (+10 STR): 35 + 82 = 117.
    s.observe(lc).attack_damage.assert_eq(117);
    s.set_hp(foe_real, 1);
    s.hero(lc)
        .cast_on(Ab::DUEL, foe_real)
        .until_effect(lc, Ef::DUEL_DAMAGE_BOOST);
    s.advance(100.ms());
    s.observe(lc).attack_damage.assert_eq(147);

    // The Manta illusion has DUEL_DAMAGE_BOOST too and shows 147.
    s.hero(lc).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let illu = s.illusion(lc, 0);
    s.unit(illu).hold();
    s.observe(illu)
        .has_effect(Ef::DUEL_DAMAGE_BOOST)
        .assert_true();
    s.observe(illu).attack_damage.assert_eq(147);
}

#[test]
fn moment_of_courage_counts_the_swings_begun_at_legion_commander() {
    // Rank 1 strikes back at every seventh attack. Live the counter falls as an attack on her
    // begins: seven swings of Lina, each broken off before her 0.75 s attack point is over, draw
    // the counterattack and its 55 % lifesteal. dotaoss counts none of them.
    let (mut s, [lc, lina]) = TestServer::arena([
        Seat::rad(HeroId::LEGION_COMMANDER)
            .level(7)
            .learn(Ab::MOMENT_OF_COURAGE, 1),
        Seat::dire(HeroId::LINA)
            .east(130)
            .level(1)
            .items([ItemId::HEART, ItemId::HEART]),
    ])
    .no_auto_attack()
    .build();
    s.set_hp(lc, 400);
    s.hero(lc).attack(lina);
    let swing_and_break_off = |s: &mut TestServer| {
        s.hero(lina).attack(lc);
        s.advance(500.ms());
        s.hero(lina).stop();
        s.advance(700.ms());
    };
    for _ in 0..5 {
        swing_and_break_off(&mut s);
    }
    // Control: no swing has landed, and the sixth draws nothing but her 1.2 s of regeneration.
    let own_regeneration = 0..=8;
    let before_sixth = s.observe(lc).hp;
    swing_and_break_off(&mut s);
    let after_sixth = s.observe(lc).hp;
    (after_sixth - before_sixth).assert_in(Interval::data("regeneration", own_regeneration));
    let before_seventh = s.observe(lc).hp;
    swing_and_break_off(&mut s);
    let after_seventh = s.observe(lc).hp;
    (after_seventh - before_seventh).assert_in(Interval::data(
        "55 % of a blow of 80..=95 through 3.5 armor, and regeneration",
        36..=52,
    ));
}

#[test]
fn duelists_go_on_attacking_each_other_after_the_duel() {
    // Live, with auto-attack off, Legion Commander and Axe swing on at each other when neither
    // has fallen by the end of a rank 1 Duel (4 s). dotaoss leaves both standing.
    let (mut s, [lc, foe]) = TestServer::arena([
        Seat::rad(HeroId::LEGION_COMMANDER)
            .level(12)
            .learn(Ab::DUEL, 1)
            .items([ItemId::HEART, ItemId::HEART]),
        Seat::dire(HeroId::AXE)
            .east(130)
            .level(12)
            .items([ItemId::HEART, ItemId::HEART]),
    ])
    .no_auto_attack()
    .build();
    let fight = s.checkpoint();
    s.hero(lc)
        .cast_on(Ab::DUEL, foe)
        .until_effect(foe, Ef::DUEL);
    // Control: they fight for the length of the Duel.
    s.advance(3.8.s());
    // Either deals 69 to 97 a blow, and swings once in 1.0 to 1.3 s.
    let during = || Interval::data("three to five blows of 69..=97", 207..=485);
    let past = || Interval::data("two to four blows of 69..=97", 138..=388);
    s.observe_damage_since(fight, foe)
        .total()
        .assert_in(during());
    s.observe_damage_since(fight, lc)
        .total()
        .assert_in(during());

    s.advance(700.ms());
    s.observe(foe).has_effect(Ef::DUEL).assert_false();
    let after = s.checkpoint();
    s.advance(3.s());
    s.observe_damage_since(after, foe).total().assert_in(past());
    s.observe_damage_since(after, lc).total().assert_in(past());
}

#[test]
fn moment_of_courage_strike_is_the_damage_of_the_ability() {
    // Legion Commander at level 7: 33..=37 and 41 strength, through the 3.5 armor of Lina.
    let blow = || Interval::data("a blow of 74..=78 through 3.5 armor", 61..=65);
    let (mut s, [lc, lina]) = TestServer::arena([
        Seat::rad(HeroId::LEGION_COMMANDER)
            .level(7)
            .learn(Ab::MOMENT_OF_COURAGE, 1),
        Seat::dire(HeroId::LINA)
            .east(130)
            .level(1)
            .items([ItemId::HEART, ItemId::HEART]),
    ])
    .no_auto_attack()
    .build();
    // Control: a blow of her own is told as an attack.
    let own = s.checkpoint();
    s.hero(lc).attack(lina).until_hit_on(lina);
    s.observe_damage_since(own, lina)
        .by_attack()
        .assert_in(blow());

    // Lina swings once in 1.3 s: ten seconds hold her seventh attack, and not the fourteenth.
    let struck_back = s.checkpoint();
    s.hero(lina).attack(lc);
    s.advance(10.s());
    s.observe_damage_since(struck_back, lina)
        .by_ability(Ab::MOMENT_OF_COURAGE)
        .assert_in(blow());
}

#[test]
fn moment_of_courage_does_not_counterattack_while_stunned() {
    // While stunned (e.g., Bane Fiend's Grip during Duel), Legion Commander cannot execute a
    // Moment of Courage counterattack even after taking 5+ incoming attacks.
    let (mut s, [lc, sniper, bane]) = TestServer::arena([
        Seat::rad(HeroId::LEGION_COMMANDER)
            .level(20)
            .learn(Ab::MOMENT_OF_COURAGE, 4)
            .learn(Ab::DUEL, 3)
            .items([ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::SNIPER)
            .east(120)
            .level(15)
            .items([
                "item_hyperstone",
                "item_hyperstone",
                "item_heart",
                "item_heart",
            ])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::BANE)
            .offset(120, 200)
            .level(6)
            .learn(Ab::FIENDS_GRIP, 1)
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Start Duel, then immediately Fiend's Grip LC.
    s.hero(lc)
        .cast_on(Ab::DUEL, sniper)
        .until_effect(sniper, Ef::DUEL);
    s.hero(bane)
        .cast_on(Ab::FIENDS_GRIP, lc)
        .until_effect(lc, Ef::BANE_FIENDS_GRIP);
    s.observe(lc).stunned.assert_true();

    // Measure over 2.2s while LC is continuously stunned and Sniper lands 5+ attacks on LC.
    let m_stun = s.checkpoint();
    s.advance(2.2.s());
    s.observe(lc).stunned.assert_true();
    // Positive control: Sniper landed multiple hits on stunned LC.
    s.observe_damage_since(m_stun, lc)
        .by_attack()
        .assert_in(Interval::data(
            "Sniper hits stunned LC during Fiend's Grip",
            150..=1200,
        ));
    // Probe: stunned LC deals 0 counterattack damage to Sniper!
    s.observe_damage_since(m_stun, sniper).total().assert_eq(0);
}

#[test]
fn moment_of_courage_does_not_counterattack_while_hexed() {
    // While hexed (Lion Hex during Duel), Legion Commander cannot execute a Moment of Courage
    // counterattack even after taking 5+ incoming attacks.
    let (mut s, [lc, sniper, lion]) = TestServer::arena([
        Seat::rad(HeroId::LEGION_COMMANDER)
            .level(20)
            .learn(Ab::MOMENT_OF_COURAGE, 4)
            .learn(Ab::DUEL, 3)
            .items([ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::SNIPER)
            .east(120)
            .level(15)
            .items([
                "item_hyperstone",
                "item_hyperstone",
                "item_heart",
                "item_heart",
            ])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .offset(120, 200)
            .level(7)
            .learn(Ab::HEX, 4)
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(lc)
        .cast_on(Ab::DUEL, sniper)
        .until_effect(sniper, Ef::DUEL);
    s.hero(lion)
        .cast_on(Ab::HEX, lc)
        .until_effect(lc, Ef::LION_VOODOO);
    s.observe(lc).hexed.assert_true();

    let m_hex = s.checkpoint();
    s.advance(2.2.s());
    s.observe(lc).hexed.assert_true();
    s.observe_damage_since(m_hex, lc)
        .by_attack()
        .assert_in(Interval::data(
            "Sniper hits hexed LC during Duel",
            150..=1200,
        ));
    s.observe_damage_since(m_hex, sniper).total().assert_eq(0);
}

/// Both duelists are told one clock, full as the Duel begins: longer by the caster's debuff
/// amplification, shorter by the challenged hero's status resistance.
#[test]
fn both_duelists_are_told_a_whole_clock_whatever_lengthens_or_shortens_the_duel() {
    let caster = Seat::rad(HeroId::LEGION_COMMANDER)
        .level(6)
        .learn(Ab::DUEL, 1);
    let timeless = Some(item("item_enhancement_timeless"));
    let amplifier = caster.clone().neutral(4, "item_safety_bubble", timeless);
    let foe = Seat::dire(HeroId::SNIPER).east(140);
    let resister = foe.clone().item(ItemId::SANGE_AND_YASHA);
    let duels = [
        duel_clocks(caster.clone(), foe.clone()),
        duel_clocks(amplifier, foe),
        duel_clocks(caster, resister),
    ];
    let ran = duels.map(|pair| pair.map(|clock| clock.total.count() - clock.left.count()));
    assert!(
        ran.as_flattened().iter().all(|&ticks| ticks <= 1),
        "{duels:?}"
    );
    let [plain, amplified, resisted] = duels.map(|[on_caster, on_foe]| {
        assert_eq!(on_caster, on_foe);
        on_foe.total
    });
    assert!(resisted < plain && plain < amplified, "{duels:?}");
}

/// The Duel's clock on the caster and on the challenged hero as it begins.
fn duel_clocks(caster: Seat, foe: Seat) -> [CooldownView; 2] {
    let (mut s, seats) = TestServer::arena([caster, foe]).passive().build();
    s.advance(100.ms());
    s.hero(seats[0])
        .cast_on(Ab::DUEL, seats[1])
        .until_effect(seats[1], Ef::DUEL);
    seats.map(|seat| {
        s.view(seat)
            .effect(Ef::DUEL)
            .and_then(|effect| effect.time)
            .expect("a duelist")
    })
}

#[test]
#[ignore = "pv3 RED: a Duel sent back by Lotus Orb leaves Legion Commander free to cast"]
fn duel_sent_back_by_lotus_orb_silences_and_taunts_its_caster() {
    let (mut s, [legion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LEGION_COMMANDER)
            .level(25)
            .learn(Ab::DUEL, 3),
        Seat::dire(HeroId::SVEN)
            .east(130)
            .level(20)
            .item("item_lotus_orb"),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.advance(200.ms());
    s.hero(foe).use_item_on("item_lotus_orb", foe).until_cast();
    s.hero(legion).cast_on(Ab::DUEL, foe).until_cast();
    s.advance(400.ms());
    s.observe(foe).silenced.assert_true();
    s.observe(legion).silenced.assert_true();
    s.observe(legion).taunted.assert_true();
}

/// Lifesteal is whole from heroes and 60% from creeps, and live a creep-hero is a hero to it. Seven
/// swings of Lina, each broken off before it lands, draw one counterattack on the Spirit Bear.
#[test]
#[ignore = "pv3 RED: Moment of Courage leeches from a creep-hero as from a creep"]
fn moment_of_courage_leeches_in_full_from_a_spirit_bear() {
    let (mut s, [legion, druid, lina]) = TestServer::arena([
        Seat::rad(HeroId::LEGION_COMMANDER)
            .level(7)
            .learn(Ab::MOMENT_OF_COURAGE, 1)
            .items(["item_relic"; 3]),
        Seat::dire(HeroId::LONE_DRUID).east(1500).level(10),
        Seat::dire(HeroId::LINA).offset(0, 200),
    ])
    .no_auto_attack()
    .build();
    let bear = spirit_bear_at(&mut s, druid, arena_east(130));
    s.unit(bear).disarm_self(20.s());
    s.set_hp(legion, 400);
    s.hero(legion).attack(bear);
    let swing_and_break_off = |s: &mut TestServer| {
        s.hero(lina).attack(legion);
        s.advance(500.ms());
        s.hero(lina).stop();
        s.advance(700.ms());
    };
    for _ in 0..5 {
        swing_and_break_off(&mut s);
    }
    // Control: the sixth swing draws nothing but 1.2 s of regeneration.
    let before_sixth = s.observe(legion).hp;
    swing_and_break_off(&mut s);
    let after_sixth = s.observe(legion).hp;
    (after_sixth - before_sixth).assert_in(Interval::data("regeneration", 0..=8));
    let before_seventh = s.observe(legion).hp;
    let seventh = s.checkpoint();
    swing_and_break_off(&mut s);
    // Control: the counterattack itself.
    s.observe_damage_since(seventh, bear)
        .by_ability(Ab::MOMENT_OF_COURAGE)
        .assert_in(Interval::data("a blow with three relics", 165..=190));
    let after_seventh = s.observe(legion).hp;
    (after_seventh - before_seventh).assert_in(Interval::data(
        "55% of the blow and 1.2 s of regeneration",
        91..=113,
    ));
}
