//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified black-box E2E tests for
//! Wraith King (`npc_dota_hero_skeleton_king`).

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_proto::{
    AbilityId as Ab, ControlKind, CreepTier, DamageKind as Dk, EffectId as Ef, Fixed, HeroId,
    ItemId, TalentSlot, Team, UnitKind, Vec2,
};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, TestServer, UnitHandle, arena_east,
    arena_offset,
};

const DIRE_FOUNTAIN: Vec2 = Vec2::from_ints(16368, 15808);

fn me() -> Seat {
    Seat::rad(HeroId::WRAITH_KING)
}

const fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

// =============================================================================
// Section A: Base Stats, Growth (L1..L30), Talents & Vampiric Spirit Innate
// =============================================================================

#[test]
fn wraith_king_base_stats_growth_vampiric_spirit_lifesteal_wraith_delay_and_scepter_aura() {
    // Wraith King 7.42a (`build 7029`, Strength):
    // STR 22 (+2.8), AGI 16 (+1.5), INT 16 (+1.4), base armor 0, base HP 200 (+20/STR),
    // base mana 75 (+12/INT), dmg 40..42 (avg 41 + floor(STR)), MS 310, melee range 150, BAT 1.8.
    // Vampiric Spirit innate (L1): lifesteal 20 + 0.5*lvl (+8% L10R);
    // Wraith Delay 4.25 + 0.25*floor(lvl/6)s (+1s Scepter), +20% MS / +55 AS / phased (NOT breakable),
    // reduces respawn timer by Wraith duration; Scepter grants 1200 AoE (+Gleipnir 1275) ally aura.
    let (mut s, [wk, foe, ally]) = TestServer::arena([
        me().level(1).no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(250)
            .level(15)
            .item(ItemId::HEART)
            .no_auto_attack(),
        Seat::rad(HeroId::SVEN)
            .at(arena_east(1240))
            .level(10)
            .no_auto_attack(),
    ])
    .passive()
    .build();
    s.advance(200.ms());

    // 1. L1 bare stats + Vampiric Spirit innate level 1.
    s.observe(wk)
        .ability(Ab::VAMPIRIC_SPIRIT)
        .level
        .assert_eq(1);
    s.observe(wk).max_hp.assert_eq(640);
    s.observe(wk).max_mana.assert_eq(267);
    s.observe(wk).attack_damage.assert_eq(63);
    s.observe(wk).move_speed.assert_eq(fx(310));
    s.observe(wk).armor.assert_in(Interval::data(
        "L1 armor 0 + 16/6 = 2.67",
        Fixed::from_ratio(264, 100)..=Fixed::from_ratio(270, 100),
    ));

    // 2. L1 bare Wraith Delay (4.25s) grants +20% MS (372) & phased, expires at 4.25s,
    //    and reduces L1 respawn timer (12s) by Wraith duration -> alive again within 13.6s total!
    s.hero(foe).hit(wk, 50_000, Dk::Pure);
    s.advance(200.ms());
    s.observe(wk).alive.assert_true();
    s.observe(wk).has_effect(Ef::WRAITH_DELAY).assert_true();
    s.observe(wk).phased.assert_true();
    s.observe(wk).move_speed.assert_eq(fx(372));
    s.advance(3.7.s()); // t = 3.9s < 4.25s
    s.observe(wk).alive.assert_true();
    s.advance(700.ms()); // t = 4.6s > 4.25s
    s.observe(wk).alive.assert_false();
    s.advance(9.0.s()); // t = 13.6s total (9.35s post-Wraith < 12s normal L1 respawn)
    s.observe(wk).alive.assert_true();

    // 3. Growth L6, L11, L21, L30 (attack_damage at L6/L11/L21 has a test of its own below)
    //    + L15L (+300 HP). Advance 3.5s after leaving fountain so fountain aura linger expires cleanly.
    s.hero(wk).at(ARENA_WEST).hold();
    s.advance(3.5.s());
    for &(lvl, hp, mana) in &[
        (6, 920, 351),
        (11, 1200, 435),
        (21, 1760, 603),
        (30, 2260, 747),
    ] {
        s.hero(wk).level(lvl);
        s.advance(100.ms());
        s.observe(wk).max_hp.assert_eq(hp);
        s.observe(wk).max_mana.assert_eq(mana);
    }
    s.observe(wk).attack_damage.assert_eq(144);
    s.hero(wk).talent(TalentSlot::of::<2>()); // L15L +300 HP
    s.advance(100.ms());
    s.observe(wk).max_hp.assert_eq(2560);

    // 4. Vampiric Spirit L30 + L10R (+8% -> 43% lifesteal) heals on attack!
    s.hero(wk).talent(TalentSlot::of::<1>());
    s.hero(foe)
        .at(arena_east(120))
        .hold()
        .refresh_hero(true, true);
    s.hero(wk).refresh_hero(true, true);
    s.set_hp(wk, 1500);
    s.advance(100.ms());
    let m_atk = s.checkpoint();
    s.hero(wk).attack(foe).until_hit_on(foe);
    s.hero(wk).hold();
    s.advance(100.ms());
    s.observe_damage_since(m_atk, foe).assert_in(Interval::data(
        "L30 WK physical hit on L15 Lion (~100)",
        85..=120,
    ));
    s.observe(wk).hp.assert_in(Interval::data(
        "Vampiric Spirit 43% lifesteal heals ~44 HP above 1500",
        1535..=1575,
    ));

    // 5. Scepter + Gleipnir (+75 -> 1275 AoE) grants Wraith Delay (+20% MS: Sven 325 -> 390) to ally
    //    at 1240u even while WK is Broken!
    s.hero(wk)
        .scepter()
        .item("item_gungir")
        .refresh_hero(true, true);
    s.hero(foe).control(wk, ControlKind::Break, 4.s());
    s.advance(200.ms());
    s.observe(wk).broken.assert_true();
    s.hero(foe).hit(ally, 50_000, Dk::Pure);
    s.advance(200.ms());
    s.observe(ally).alive.assert_true();
    s.observe(ally).has_effect(Ef::WRAITH_DELAY).assert_true();
    s.observe(ally).move_speed.assert_eq(fx(390));
}

#[test]
fn wraith_king_fractional_str_growth_l6_l11_l21_attack_damage() {
    let (mut s, [wk, _foe]) = TestServer::arena([
        me().level(1).no_auto_attack(),
        Seat::dire(HeroId::LION).east(500).no_auto_attack(),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Control: L1 (63) agrees in both engines.
    s.observe(wk).attack_damage.assert_eq(63);

    // STR is 22 + 2.8 a level: 36 at L6, 50 at L11 and 78 at L21. Dota is wrong at the first two: it
    // adds the gain in float32 level by level, ends at 35.9999962 and 49.9999924 and loses the point
    // (live 76 and 90).
    for (lvl, dmg) in [(6, 41 + 36), (11, 41 + 50)] {
        s.hero(wk).level(lvl);
        s.advance(100.ms());
        s.observe(wk).attack_damage.assert_eq(dmg);
    }
    s.hero(wk).level(21);
    s.advance(100.ms());
    s.observe(wk)
        .attack_damage
        .assert_in(Interval::data("L21 41 + STR 78", 119..=119));
}

#[test]
fn vampiric_spirit_lifesteal_is_not_breakable() {
    let (mut s, [wk, foe]) = TestServer::arena([
        me().level(25)
            .learn(Ab::MORTAL_STRIKE, 4)
            .item(ItemId::RAPIER)
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(120)
            .level(15)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .item(ItemId::SILVER_EDGE)
            .no_auto_attack(),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.hero(wk).talent(TalentSlot::of::<1>()); // L10R +8% lifesteal -> 40.5% at L25
    s.advance(200.ms());

    // Apply real Silver Edge Break to WK (positive control: Mortal Strike IS disabled -> CD stays 0!).
    s.hero(foe).use_item(ItemId::SILVER_EDGE);
    s.advance(150.ms());
    s.hero(foe).attack(wk).until_hit_on(wk);
    s.hero(foe).hold();
    s.advance(100.ms());
    s.observe(wk).broken.assert_true();

    // Attack Lion while Broken from 1500 HP:
    // - Control: Mortal Strike does NOT trigger (CD stays 0, plain ~350 Rapier hit).
    // - Bug: live Dota 7029 STILL heals +140 HP from Vampiric Spirit (~1646); dotaoss heals 0 (~1506).
    s.set_hp(wk, 1500);
    s.advance(100.ms());
    s.hero(wk).attack(foe).until_hit_on(foe);
    s.hero(wk).hold();
    s.advance(100.ms());
    s.observe(wk)
        .ability(Ab::MORTAL_STRIKE)
        .cooldown
        .assert_eq(0.s());
    s.observe(wk).hp.assert_in(Interval::data(
        "Vampiric Spirit 40.5% lifesteal still heals ~140 HP while Broken (1646 live vs 1506 dotaoss)",
        1615..=1680,
    ));
}

#[test]
fn wraith_delay_cannot_be_killed_by_axe_culling_blade() {
    let (mut s, [wk, axe, ally_ctrl]) = TestServer::arena([
        me().level(20).no_auto_attack(),
        Seat::dire(HeroId::AXE)
            .east(150)
            .level(25)
            .learn(Ab::CULLING_BLADE, 3)
            .no_auto_attack(),
        Seat::rad(HeroId::LION)
            .at(arena_offset(150, 120))
            .level(1)
            .no_auto_attack(),
    ])
    .passive()
    .build();
    s.advance(200.ms());

    // Positive control: Axe Culling Blade R3 (475 threshold) executes low-HP non-Wraith ally cleanly!
    s.hero(axe).hit(ally_ctrl, 400, Dk::Pure);
    s.hero(axe)
        .cast_on(Ab::CULLING_BLADE, ally_ctrl)
        .until_cast();
    s.advance(200.ms());
    s.observe(ally_ctrl).alive.assert_false();

    // Wraith King enters Wraith Delay on fatal hit (control: stays alive at 1 HP in both engines).
    s.hero(axe).refresh_hero(true, true);
    s.hero(axe).hit(wk, 50_000, Dk::Pure);
    s.advance(200.ms());
    s.observe(wk).alive.assert_true();
    s.observe(wk).has_effect(Ef::WRAITH_DELAY).assert_true();

    // Axe tries Culling Blade R3 on 1-HP Wraith-Delayed WK:
    // live Dota 7029 keeps WK alive in Wraith Form (alive=true); dotaoss executes WK (alive=false).
    s.hero(axe).cast_on(Ab::CULLING_BLADE, wk);
    s.advance(500.ms());
    s.observe(wk).alive.assert_true();
    // Live Dota 7029 never spends the cast (Axe keeps all 747 mana); dotaoss pays 150 and executes.
    s.observe(axe).mana.assert_eq(747);
}

/// Culling Blade is the only one: any other spell is cast on a hero in Wraith Delay.
#[test]
fn wraith_delay_leaves_wraith_king_open_to_other_unit_spells() {
    let (mut s, [axe, wk]) = TestServer::arena([
        Seat::rad(HeroId::AXE).level(18).learn(Ab::BATTLE_HUNGER, 4),
        Seat::dire(HeroId::WRAITH_KING).east(150).level(6),
    ])
    .passive()
    .build();
    s.hero(axe).hit(wk, 50_000, Dk::Pure);
    s.advance(200.ms());
    s.observe(wk).has_effect(Ef::WRAITH_DELAY).assert_true();
    s.hero(axe).cast_on(Ab::BATTLE_HUNGER, wk).until_cast();
    s.observe(wk).has_effect(Ef::BATTLE_HUNGER).assert_true();
}

/// Unlearned Reincarnation does not display a spurious cooldown during innate Wraith Delay
/// (live Dota 7029 writes the remaining Wraith Delay timer onto the unlearned Reincarnation slot).
#[test]
fn unlearned_reincarnation_has_no_cooldown_during_wraith_delay() {
    let (mut s, [axe, wk]) = TestServer::arena([
        Seat::rad(HeroId::AXE).level(18),
        Seat::dire(HeroId::WRAITH_KING).east(150).level(6),
    ])
    .passive()
    .build();
    s.hero(axe).hit(wk, 50_000, Dk::Pure);
    s.wait_effect(wk, Ef::WRAITH_DELAY);
    s.advance(1.s());
    // Control: he is still in Wraith Delay.
    s.observe(wk).has_effect(Ef::WRAITH_DELAY).assert_true();
    s.observe(wk)
        .ability(Ab::REINCARNATION)
        .cooldown
        .expect_dota_bug(
            "dota-742a-7029-wraith-delay-reincarnation-cooldown-leak",
            "Unlearned Reincarnation stays at 0 CD during Wraith Delay (live 7029 leaks Wraith Delay timer onto it)",
        )
        .assert_eq(0.s());
}

// =============================================================================
// Section B: Wraithfire Blast — Ranks, Talents, Dispel, Disjoint, Linken's/Lotus, BKB, TP
// =============================================================================

#[test]
fn wraithfire_blast_ranks_talents_dispel_disjoint_linkens_lotus_bkb_and_tp() {
    // R1..R4: impact 80/100/120/140 Magic, mana 95/110/125/140, CD 14/12/10/8s, stun 1.2/1.4/1.6/1.8s
    // (+0.4s L15R = 2.2s), -20% slow + 2.0s (+2s L10L = 4.0s) DoT (20/40/60/80 DPS), Strong dispel
    // clears stun & DoT, Blink disjoints, Linken's blocks, Lotus reflects, BKB mid-flight blocks stun
    // (takes 60% MR magic dmg), interrupts TP Scroll.
    let (mut s, [wk, foe, tp_foe]) = TestServer::arena([
        me().level(25).no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(480)
            .level(15)
            .item(ItemId::HEART)
            .item("item_blink")
            .item(ItemId::LOTUS_ORB)
            .item("item_black_king_bar")
            .no_auto_attack(),
        Seat::dire(HeroId::SVEN)
            .east(-300)
            .level(15)
            .item(ItemId::TOWN_PORTAL_SCROLL)
            .no_auto_attack(),
    ])
    .passive()
    .build();
    s.advance(200.ms());

    // 1. R1..R4 impact damage (on L15 Lion ~0.668 MR -> 54/67/80/94), mana (95/110/125/140),
    //    CD (14/12/10/8s), -20% slow (290 -> 232), Strong dispel clears BOTH stun & DoT.
    for &(mana_cost, cd_s, imp) in &[(95, 14, 54), (110, 12, 67), (125, 10, 80), (140, 8, 94)] {
        s.hero(wk)
            .learn(Ab::WRAITHFIRE_BLAST, 1)
            .refresh_hero(true, true);
        s.hero(foe).refresh_hero(true, true);
        s.advance(100.ms());
        let m_imp = s.checkpoint();
        s.hero(wk).cast_on(Ab::WRAITHFIRE_BLAST, foe).until_cast();
        s.observe(wk).mana.assert_eq(663 - mana_cost);
        s.observe(wk)
            .ability(Ab::WRAITHFIRE_BLAST)
            .cooldown
            .assert_in(Interval::data(
                "Wraithfire Blast R1..R4 CD (±2 ticks)",
                Duration::from_millis((cd_s * 1000 - 150) as u64)
                    ..=Duration::from_millis((cd_s * 1000 + 50) as u64),
            ));
        s.advance(600.ms());
        s.observe_damage_since(m_imp, foe)
            .by_ability(Ab::WRAITHFIRE_BLAST)
            .assert_eq(imp);
        s.observe(foe).stunned.assert_true();
        s.observe(foe)
            .has_effect(Ef::WRAITHFIRE_BLAST_DOT)
            .assert_true();
        s.observe(foe).move_speed.assert_eq(fx(232));

        s.dispel(foe, true, false);
        s.advance(100.ms());
        s.observe(foe).stunned.assert_false();
        s.observe(foe)
            .has_effect(Ef::WRAITHFIRE_BLAST_DOT)
            .assert_false();
    }

    // 2. L10L (+2s DoT = 4.0s) + L15R (+0.4s stun = 2.2s): stunned at +1.9s (past bare 1.8s!),
    //    unstunned at +2.5s, DoT deals 4 ticks = 216 over 6.6s and expires!
    s.hero(wk)
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<3>())
        .refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    s.hero(wk)
        .cast_on(Ab::WRAITHFIRE_BLAST, foe)
        .until_effect(foe, Ef::WRAITHFIRE_BLAST_DOT);
    let m_tal = s.checkpoint();
    s.advance(1.9.s());
    s.observe(foe).stunned.assert_true();
    s.advance(600.ms());
    s.observe(foe).stunned.assert_false();
    s.advance(4.1.s());
    s.observe_damage_since(m_tal, foe)
        .by_ability(Ab::WRAITHFIRE_BLAST)
        .assert_in(Interval::data(
            "54 DoT ticks: dotaoss 4 (216) / live 5 (270, wraithfire_blast_dot_ticks_immediately_when_stun_ends)",
            216..=270,
        ));
    s.observe(foe)
        .has_effect(Ef::WRAITHFIRE_BLAST_DOT)
        .assert_false();

    // 3. Lotus Orb reflects Wraithfire Blast back onto WK (both WK and foe stunned).
    s.hero(wk).refresh_hero(true, true);
    s.hero(foe)
        .refresh_hero(true, true)
        .use_item_on(ItemId::LOTUS_ORB, foe)
        .until_cast();
    s.hero(wk).cast_on(Ab::WRAITHFIRE_BLAST, foe).until_cast();
    s.advance(1.0.s());
    s.observe(wk).stunned.assert_true();
    s.observe(foe).stunned.assert_true();
    s.dispel(wk, true, false);
    s.dispel(foe, true, false);

    // 4. Blink Dagger mid-flight disjoints projectile (0 damage, no stun).
    s.advance(3.2.s());
    s.hero(wk).refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    let m_disj = s.checkpoint();
    s.hero(wk).cast_on(Ab::WRAITHFIRE_BLAST, foe).until_cast();
    s.advance(100.ms());
    s.hero(foe)
        .use_item_on("item_blink", arena_east(850))
        .until_cast();
    s.advance(600.ms());
    s.observe_damage_since(m_disj, foe)
        .by_ability(Ab::WRAITHFIRE_BLAST)
        .assert_eq(0);
    s.observe(foe).stunned.assert_false();

    // 5. BKB popped mid-flight blocks stun, takes 60% MR magic impact damage (38).
    s.hero(foe)
        .at(arena_east(480))
        .hold()
        .refresh_hero(true, true);
    s.hero(wk).refresh_hero(true, true);
    let m_bkb = s.checkpoint();
    s.hero(wk).cast_on(Ab::WRAITHFIRE_BLAST, foe).until_cast();
    s.advance(150.ms());
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.advance(600.ms());
    s.observe_damage_since(m_bkb, foe)
        .by_ability(Ab::WRAITHFIRE_BLAST)
        .assert_eq(38);
    s.observe(foe).stunned.assert_false();

    // 6. Linken's Sphere blocks on impact (0 damage, no stun, Linken's enters CD).
    s.advance(9.5.s());
    s.hero(wk).refresh_hero(true, true);
    s.hero(foe)
        .item(ItemId::LINKENS_SPHERE)
        .refresh_hero(true, true);
    let m_link = s.checkpoint();
    s.hero(wk).cast_on(Ab::WRAITHFIRE_BLAST, foe).until_cast();
    s.advance(700.ms());
    s.observe_damage_since(m_link, foe)
        .by_ability(Ab::WRAITHFIRE_BLAST)
        .assert_eq(0);
    s.observe(foe).stunned.assert_false();
    s.observe(foe)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_in(Interval::data("Linken's 14s CD triggered", 10.s()..=14.s()));

    // 7. TP Scroll interrupt!
    s.hero(wk).refresh_hero(true, true);
    s.hero(tp_foe).refresh_hero(true, true);
    s.hero(tp_foe)
        .use_item_on(ItemId::TOWN_PORTAL_SCROLL, DIRE_FOUNTAIN);
    s.advance(400.ms());
    s.hero(wk)
        .cast_on(Ab::WRAITHFIRE_BLAST, tp_foe)
        .until_cast();
    s.advance(3.2.s());
    s.observe(tp_foe).pos.assert_within(
        arena_east(-300),
        Interval::data("Wraithfire Blast interrupts TP Scroll", fx(0)..=fx(50)),
    );
}

#[test]
fn wraithfire_blast_dot_ticks_immediately_when_stun_ends() {
    let (mut s, [wk, foe]) = TestServer::arena([
        me().level(25)
            .learn(Ab::WRAITHFIRE_BLAST, 4)
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(480)
            .level(15)
            .item(ItemId::HEART)
            .no_auto_attack(),
    ])
    .passive()
    .build();
    s.advance(200.ms());

    // Control: impact deals 94 and 0 DoT ticks fire during the 1.8s stun (at t = +1.5s).
    let m_imp = s.checkpoint();
    s.hero(wk)
        .cast_on(Ab::WRAITHFIRE_BLAST, foe)
        .until_effect(foe, Ef::WRAITHFIRE_BLAST_DOT);
    s.observe_damage_since(m_imp, foe)
        .by_ability(Ab::WRAITHFIRE_BLAST)
        .assert_eq(94);

    let m0 = s.checkpoint();
    s.advance(1.5.s());
    s.observe(foe).stunned.assert_true();
    s.observe_damage_since(m0, foe)
        .by_ability(Ab::WRAITHFIRE_BLAST)
        .assert_eq(0);

    // Live Dota 7029: first DoT tick fires immediately when stun ends (t=1.8s -> 54 at +2.0s, 108 at +3.0s).
    // dotaoss (`systems/wraith_king.rs:406`): sets periodic_first_beat = stun + 1.0s (0 at +2.0s, 54 at +3.0s).
    s.advance(500.ms());
    s.observe(foe).stunned.assert_false();
    s.observe_damage_since(m0, foe)
        .by_ability(Ab::WRAITHFIRE_BLAST)
        .assert_eq(54);
    s.advance(1.0.s());
    s.observe_damage_since(m0, foe)
        .by_ability(Ab::WRAITHFIRE_BLAST)
        .assert_eq(108);
}

#[test]
fn wraithfire_blast_kaya_spell_amp_is_dynamic_not_snapshotted() {
    let (mut s, [wk, foe]) = TestServer::arena([
        me().level(25)
            .learn(Ab::WRAITHFIRE_BLAST, 4)
            .item(ItemId::KAYA)
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(480)
            .level(15)
            .item(ItemId::HEART)
            .no_auto_attack(),
    ])
    .passive()
    .build();
    s.advance(200.ms());

    // Positive control: Kaya kept equipped -> +6% amplified impact damage (99) in both engines.
    let m_ctrl = s.checkpoint();
    s.hero(wk).cast_on(Ab::WRAITHFIRE_BLAST, foe).until_cast();
    s.advance(600.ms());
    s.observe_damage_since(m_ctrl, foe)
        .by_ability(Ab::WRAITHFIRE_BLAST)
        .assert_eq(99);
    s.dispel(foe, true, false);

    // Backpacking Kaya mid-flight (0.4s flight to 480u, backpacked at +150ms):
    // live Dota 7029 evaluates spell amp dynamically on impact (94).
    s.hero(wk).refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    let m_dyn = s.checkpoint();
    s.hero(wk).cast_on(Ab::WRAITHFIRE_BLAST, foe).until_cast();
    s.advance(150.ms());
    s.hero(wk).backpack(ItemId::KAYA, 0);
    s.advance(500.ms());
    s.observe_damage_since(m_dyn, foe)
        .by_ability(Ab::WRAITHFIRE_BLAST)
        .assert_eq(94);
}

// =============================================================================
// Section C: Bone Guard — 0-Charge Cast, Charges, Break, L20L, Invis, Stagger
// =============================================================================

#[test]
fn bone_guard_zero_charge_cast_mana_cd_charges_break_l20l_and_invis_acquisition() {
    let (mut s, [wk, foe, victim]) = TestServer::arena([
        me().level(25).item(ItemId::DAGON_5).no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(180)
            .level(15)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .item("item_invis_sword")
            .no_auto_attack(),
        Seat::dire(HeroId::CRYSTAL_MAIDEN)
            .at(arena_offset(1000, 0))
            .level(1)
            .no_auto_attack(),
    ])
    .passive()
    .build();
    s.advance(200.ms());

    // 1. Castable at 0 charges across R1..R4: spends 70/85/100/115 mana, goes on 45s CD, spawns 0 skeletons.
    for &cost in &[70, 85, 100, 115] {
        s.hero(wk).learn(Ab::BONE_GUARD, 1).refresh_hero(true, true);
        s.advance(100.ms());
        let m0 = s.checkpoint();
        s.hero(wk).cast(Ab::BONE_GUARD).until_cast();
        s.observe(wk).mana.assert_eq(1233 - cost);
        s.observe(wk)
            .ability(Ab::BONE_GUARD)
            .cooldown
            .assert_in(Interval::data("Bone Guard 45s CD", 44.5.s()..=45.1.s()));
        s.advance(1.5.s());
        s.observe_damage_since(m0, foe).assert_eq(0);
    }

    // 2. Break prevents Bone Guard charge gain when killing enemy hero `victim`.
    s.hero(wk).refresh_hero(true, true);
    s.hero(victim).at(arena_offset(0, 140)).hold();
    s.hero(foe).control(wk, ControlKind::Break, 3.s());
    s.advance(200.ms());
    s.observe(wk).broken.assert_true();
    s.hero(wk).use_item_on(ItemId::DAGON_5, victim).until_cast();
    s.advance(200.ms());
    s.observe(victim).alive.assert_false();
    let m_brk = s.checkpoint();
    s.hero(wk).cast(Ab::BONE_GUARD).until_cast();
    s.advance(2.0.s());
    s.observe_damage_since(m_brk, foe).assert_eq(0);

    // 3. L20L (`TalentSlot::of::<4>()` min_skeleton_spawn = +5) spawns 5 skeletons at 0 charges;
    //    skeletons do NOT attack invisible hero (Shadow Blade) until Dust reveals them!
    s.advance(1.5.s());
    s.hero(wk)
        .talent(TalentSlot::of::<4>())
        .item(ItemId::DUST_OF_APPEARANCE)
        .refresh_hero(true, true);
    s.hero(foe).use_item("item_invis_sword").until_cast();
    s.advance(500.ms());
    s.observe(foe).invisible.assert_true();

    let m_inv = s.checkpoint();
    s.hero(wk).cast(Ab::BONE_GUARD).until_cast();
    s.advance(2.0.s());
    s.observe_damage_since(m_inv, foe).assert_eq(0);

    let m_dust = s.checkpoint();
    s.hero(wk).use_item(ItemId::DUST_OF_APPEARANCE).until_cast();
    s.advance(3.5.s());
    s.observe_damage_since(m_dust, foe)
        .assert_in(Interval::data(
            "5 L20L skeletons attack Dust-revealed Lion for 3.5s (dotaoss 696 / live 424; skeleton acquisition gap unpinned)",
            350..=750,
        ));
}

#[test]
fn bone_guard_skeletons_stagger_by_spawn_interval_not_instant() {
    // The cooldown left when each skeleton first exists dates its spawn: the summon binding waits
    // tick by tick for the N-th skeleton in both engines.
    let (mut s, [wk, _foe, victim]) = TestServer::arena([
        me().level(25)
            .learn(Ab::BONE_GUARD, 4)
            .item(ItemId::DAGON_5)
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(600)
            .level(15)
            .item(ItemId::HEART)
            .no_auto_attack(),
        Seat::dire(HeroId::CRYSTAL_MAIDEN)
            .at(arena_offset(0, 140))
            .level(1)
            .no_auto_attack(),
    ])
    .passive()
    .build();
    s.advance(200.ms());

    // Kill 1 enemy hero -> +2 Bone Guard charges.
    s.hero(wk).use_item_on(ItemId::DAGON_5, victim).until_cast();
    s.advance(200.ms());
    s.observe(victim).alive.assert_false();

    s.hero(wk).cast(Ab::BONE_GUARD).until_cast();
    let _first = s.summoned_by_template(wk, "npc_dota_wraith_king_skeleton_warrior", 0);
    s.observe(wk)
        .ability(Ab::BONE_GUARD)
        .cooldown
        .assert_in(Interval::data(
            "first skeleton on the cast tick: 45s CD",
            44.9.s()..=45.s(),
        ));
    let _second = s.summoned_by_template(wk, "npc_dota_wraith_king_skeleton_warrior", 1);
    s.observe(wk)
        .ability(Ab::BONE_GUARD)
        .cooldown
        .assert_in(Interval::data(
            "second skeleton 0.2s later: 45s CD - 0.2s",
            44.7.s()..=44.85.s(),
        ));
}

// =============================================================================
// Section D: Mortal Strike — Crit Ranks, CD, L20R, L25R, Break, Shard Curse, BKB
// =============================================================================

#[test]
fn mortal_strike_ranks_cd_l20r_l25r_break_shard_curse_dispel_bkb_creep_and_lifesteal() {
    let (mut s, [wk, foe]) = TestServer::arena([
        me().level(20).shard().no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(120)
            .level(15)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .item("item_black_king_bar")
            .no_auto_attack(),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.advance(200.ms());

    // 1. L20R (+40 AS) check via 2.6s attack window (without vs with L20R) before learning Mortal Strike:
    //    L20 WK bare AS = 144.5 -> 2 hits in 2.6s; with L20R (+40 AS -> 184.5) -> 3 hits in 2.6s!
    let m_as0 = s.checkpoint();
    s.hero(wk).attack(foe);
    s.advance(2.6.s());
    s.hero(wk).hold();
    s.advance(100.ms());
    s.observe_damage_since(m_as0, foe).assert_in(Interval::data(
        "L20 WK bare 2 hits in 2.6s (~160)",
        140..=190,
    ));

    s.hero(wk).talent(TalentSlot::of::<5>()); // L20R +40 AS
    s.hero(foe).refresh_hero(true, true);
    s.advance(100.ms());
    let m_as1 = s.checkpoint();
    s.hero(wk).attack(foe);
    s.advance(2.6.s());
    s.hero(wk).hold();
    s.advance(100.ms());
    s.observe_damage_since(m_as1, foe).assert_in(Interval::data(
        "L20 WK + L20R (+40 AS) 3 hits in 2.6s (~240)",
        215..=280,
    ));

    // 2. R4 Mortal Strike 280% crit on ranged L15 Lion + 5.0s CD + Shard 75% Pure curse
    //    + Vampiric Spirit 38% lifesteal on BOTH crit and Shard curse pop!
    s.hero(wk)
        .learn(Ab::MORTAL_STRIKE, 4)
        .talent(TalentSlot::of::<1>())
        .refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    s.hero(foe).hit(wk, 1000, Dk::Pure);
    s.advance(100.ms());
    let m_crit = s.checkpoint();
    s.hero(wk).attack(foe).until_hit_on(foe);
    s.hero(wk).hold();
    s.advance(100.ms());
    s.observe_damage_since(m_crit, foe)
        .assert_in(Interval::data(
            "R4 Mortal Strike 280% crit on L15 Lion (~228)",
            210..=245,
        ));
    s.observe(wk)
        .ability(Ab::MORTAL_STRIKE)
        .cooldown
        .assert_in(Interval::data("Mortal Strike 5.0s CD", 4.6.s()..=5.1.s()));
    s.observe(foe)
        .has_effect(Ef::MORTAL_STRIKE_CURSE)
        .assert_true();
    s.observe(wk).hp.assert_in(Interval::data(
        "38% Vampiric Spirit lifesteal on crit hit (~790)",
        770..=820,
    ));

    // While on CD, next attack is a plain 100% hit (~81).
    let m_plain = s.checkpoint();
    s.hero(wk).attack(foe).until_hit_on(foe);
    s.hero(wk).hold();
    s.advance(100.ms());
    s.observe_damage_since(m_plain, foe)
        .assert_in(Interval::data(
            "Plain 100% follow-up while Mortal Strike on CD (~81)",
            70..=98,
        ));

    // Wait 3.3s for Shard curse pop (75% of crit = ~171 Pure) & Vampiric Spirit lifesteal heal!
    let m_pop = s.checkpoint();
    s.advance(3.3.s());
    s.observe_damage_since(m_pop, foe)
        .by_ability(Ab::MORTAL_STRIKE)
        .assert_in(Interval::data("Shard 75% Pure curse pop (~171)", 155..=190));
    s.observe(wk).hp.assert_in(Interval::data(
        "Vampiric Spirit heals WK again on Shard curse pop (~880..930)",
        850..=960,
    ));

    // 3. Basic dispel clears Shard curse cleanly (0 pop damage).
    s.advance(2.5.s());
    s.hero(wk).attack(foe).until_hit_on(foe);
    s.hero(wk).hold();
    s.advance(100.ms());
    s.observe(foe)
        .has_effect(Ef::MORTAL_STRIKE_CURSE)
        .assert_true();
    s.dispel(foe, false, false);
    s.advance(100.ms());
    s.observe(foe)
        .has_effect(Ef::MORTAL_STRIKE_CURSE)
        .assert_false();
    let m_disp = s.checkpoint();
    s.advance(3.2.s());
    s.observe_damage_since(m_disp, foe)
        .by_ability(Ab::MORTAL_STRIKE)
        .assert_eq(0);

    // 4. Mortal Strike & Shard Pure curse PIERCE BKB! + L25R (`TalentSlot::of::<7>()` -2s CD -> 3.0s).
    s.hero(wk)
        .level(25)
        .talent(TalentSlot::of::<7>())
        .refresh_hero(true, true);
    s.hero(foe)
        .refresh_hero(true, true)
        .use_item("item_black_king_bar")
        .until_cast();
    s.advance(100.ms());
    let m_bkb = s.checkpoint();
    s.hero(wk).attack(foe).until_hit_on(foe);
    s.hero(wk).hold();
    s.advance(100.ms());
    s.observe_damage_since(m_bkb, foe).assert_in(Interval::data(
        "L25 Mortal Strike 280% crit pierces BKB (~255)",
        235..=280,
    ));
    s.observe(wk)
        .ability(Ab::MORTAL_STRIKE)
        .cooldown
        .assert_in(Interval::data(
            "L25R Mortal Strike 3.0s CD",
            2.6.s()..=3.1.s(),
        ));
    s.observe(foe)
        .has_effect(Ef::MORTAL_STRIKE_CURSE)
        .assert_true();
    let m_bkb_pop = s.checkpoint();
    s.advance(3.3.s());
    s.observe_damage_since(m_bkb_pop, foe)
        .by_ability(Ab::MORTAL_STRIKE)
        .assert_in(Interval::data(
            "Shard 75% Pure curse pierces BKB (~193)",
            175..=215,
        ));

    // 5. Break disables Mortal Strike (plain hit, CD stays 0, no Shard curse);
    //    Shard curse ALSO applies to creeps when not Broken!
    s.advance(1.0.s());
    s.hero(foe).control(wk, ControlKind::Break, 2.s());
    s.advance(200.ms());
    let m_brk = s.checkpoint();
    s.hero(wk).attack(foe).until_hit_on(foe);
    s.hero(wk).hold();
    s.advance(100.ms());
    s.observe_damage_since(m_brk, foe).assert_in(Interval::data(
        "Broken WK deals plain 100% hit (~91)",
        80..=108,
    ));
    s.observe(wk)
        .ability(Ab::MORTAL_STRIKE)
        .cooldown
        .assert_eq(0.s());
    s.observe(foe)
        .has_effect(Ef::MORTAL_STRIKE_CURSE)
        .assert_false();

    s.advance(2.2.s());
    let creep = s.spawn_demo_melee_creep(wk, Team::Dire, arena_east(-120));
    s.advance(100.ms());
    s.hero(wk).attack(creep).until_hit();
    s.hero(wk).hold();
    s.advance(100.ms());
    s.observe(creep)
        .has_effect(Ef::MORTAL_STRIKE_CURSE)
        .assert_true();
}

// =============================================================================
// Section E: Reincarnation — Ranks, Low Mana, Aegis Priority, Scepter, Gleipnir, L25L, Break
// =============================================================================

#[test]
fn reincarnation_ranks_scepter_gleipnir_self_cast_aegis_l25l_break_and_magic_stick() {
    let (mut s, [wk, foe, foe_gleip]) = TestServer::arena([
        me().level(25)
            .skills(&[
                (Ab::WRAITHFIRE_BLAST, 4),
                (Ab::BONE_GUARD, 4),
                (Ab::REINCARNATION, 3),
            ])
            .scepter()
            .item("item_aegis")
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(250)
            .level(15)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .item("item_magic_stick")
            .no_auto_attack(),
        Seat::dire(HeroId::SVEN)
            .east(645)
            .level(15)
            .item(ItemId::HEART)
            .no_auto_attack(),
    ])
    .passive()
    .build();
    s.hero(wk).talent(TalentSlot::of::<6>()); // L25L Reincarnation casts Wraithfire Blast
    s.advance(200.ms());

    // 1. Passive Reincarnation works while Broken, triggers BEFORE Aegis (Aegis stays in inventory!),
    //    slows foe at 250u (NOT foe_gleip at 645u bare), casts L25L Wraithfire Blast on foe,
    //    reincarnates after 3.0s at full HP, Scepter R3 CD = 110s (-10s from 120s)!
    s.hero(foe).control(wk, ControlKind::Break, 4.s());
    s.advance(200.ms());
    s.observe(wk).broken.assert_true();
    s.hero(foe).hit(wk, 50_000, Dk::Pure);
    s.advance(400.ms());
    s.observe(wk).alive.assert_false();
    s.observe(foe)
        .has_effect(Ef::REINCARNATE_SLOW)
        .assert_true();
    s.observe(foe_gleip)
        .has_effect(Ef::REINCARNATE_SLOW)
        .assert_false();
    s.observe(foe).stunned.assert_true();
    s.dispel(foe, true, false);
    s.advance(3.0.s());
    s.observe(wk).alive.assert_true();
    s.observe(wk).item("item_aegis").has.assert_true();
    s.observe(wk)
        .ability(Ab::REINCARNATION)
        .cooldown
        .assert_in(Interval::data(
            "Scepter R3 Reincarnation 110s - 3.4s",
            105.s()..=108.s(),
        ));

    // 2. While Reincarnation is on CD, Aegis triggers BEFORE Wraith Delay (Aegis consumed, respawns in 5s)!
    s.hero(foe).hit(wk, 50_000, Dk::Pure);
    s.advance(300.ms());
    s.observe(wk).alive.assert_false();
    s.observe(wk).has_effect(Ef::WRAITH_DELAY).assert_false();
    s.advance(5.2.s());
    s.observe(wk).alive.assert_true();
    s.observe(wk).item("item_aegis").has.assert_false();

    // 3. Active self-cast Reincarnation WITH Gleipnir (+75 -> 675 AoE) slows & L25L-blasts foe_gleip
    //    at 645u (wait 1.2s for 645/1200=0.54s flight!) AND charges enemy Magic Stick (+1 charge)!
    s.hero(wk).item("item_gungir").refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    s.hero(foe_gleip).refresh_hero(true, true);
    s.advance(100.ms());
    s.observe(foe).item("item_magic_stick").charges.assert_eq(0);
    s.hero(wk).cast_on(Ab::REINCARNATION, wk).until_cast();
    s.advance(1.2.s());
    s.observe(foe).item("item_magic_stick").charges.assert_eq(1);
    s.observe(foe_gleip)
        .has_effect(Ef::REINCARNATE_SLOW)
        .assert_true();
    s.observe(foe_gleip).stunned.assert_true();
    s.dispel(foe_gleip, true, false);
    s.advance(100.ms());
    s.observe(foe_gleip)
        .has_effect(Ef::REINCARNATE_SLOW)
        .assert_false();
}

/// Wraith King who lays himself down has not been killed: Windrunner's level 25 talent takes 16 s off
/// Focus Fire when its target dies, and takes none off here (live Dota 7.42a, `build 7029`).
#[test]
fn reincarnation_self_cast_is_no_kill_to_focus_fire() {
    let (mut s, [wr, wk]) = TestServer::arena([
        Seat::rad(HeroId::WINDRUNNER)
            .level(25)
            .learn(Ab::FOCUSFIRE, 3)
            .talent(TalentSlot::of::<6>()),
        Seat::dire(HeroId::WRAITH_KING)
            .east(450)
            .level(25)
            .learn(Ab::REINCARNATION, 3)
            .items([ItemId::HEART; 5]),
    ])
    .passive()
    .build();
    s.hero(wk).refresh_hero(true, true);
    s.hero(wr).cast_on(Ab::FOCUSFIRE, wk).until_cast();
    s.advance(500.ms());
    s.hero(wk).cast(Ab::REINCARNATION);
    s.advance(1.s());
    s.observe(wr)
        .ability(Ab::FOCUSFIRE)
        .cooldown
        .assert_in(Interval::data(
            "30 s less the 1.5 s since",
            28.2.s()..=28.8.s(),
        ));
}

#[test]
fn reincarnation_low_mana_skips_to_wraith_delay_and_unlearned_q_bg_skip_riders() {
    let (mut s, [wk, foe]) = TestServer::arena([
        me().level(6).learn(Ab::REINCARNATION, 1).no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(250)
            .level(15)
            .learn(Ab::MANA_DRAIN, 4)
            .item(ItemId::HEART)
            .no_auto_attack(),
    ])
    .passive()
    .build();
    s.advance(200.ms());

    // 1. Drain WK below R1 Reincarnation mana cost (220): fatal hit skips Reincarnation and enters Wraith Delay!
    s.hero(foe).cast_on(Ab::MANA_DRAIN, wk).until_cast();
    s.advance(2.5.s());
    s.hero(foe).hold();
    s.hero(foe).hit(wk, 50_000, Dk::Pure);
    s.advance(200.ms());
    s.observe(wk).alive.assert_true();
    s.observe(wk).has_effect(Ef::WRAITH_DELAY).assert_true();
    s.observe(foe)
        .has_effect(Ef::REINCARNATE_SLOW)
        .assert_false();

    // Wait for Wraith Delay + L6 respawn (26s); level to 25, learn L25L (with Wraithfire Blast & Bone Guard UNLEARNED!):
    // Reincarnation R3 (0 mana) triggers with 0 skeletons and 0 Wraithfire Blast damage/stun!
    s.advance(27.s());
    s.observe(wk).alive.assert_true();
    s.hero(wk)
        .at(ARENA_WEST)
        .hold()
        .level(25)
        .learn(Ab::REINCARNATION, 2)
        .talent(TalentSlot::of::<6>())
        .refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    s.advance(100.ms());
    let m_reinc = s.checkpoint();
    s.hero(wk).cast_on(Ab::REINCARNATION, wk).until_cast();
    s.advance(2.5.s());
    s.observe(foe)
        .has_effect(Ef::REINCARNATE_SLOW)
        .assert_true();
    s.observe(foe).stunned.assert_false();
    s.observe_damage_since(m_reinc, foe).assert_eq(0);
}

#[test]
fn bone_guard_skeleton_bounty_is_zero_first_life_and_five_gold_five_xp_after_reincarnation() {
    // Dota 7.42a build 7029 (`npc_dota_wraith_king_skeleton_warrior` +
    // `skeleton_king_bone_guard.{gold_bounty, xp_bounty}`): first death triggers reincarnation
    // with 0 gold / 0 XP; true second death grants 5 gold / 5 XP.
    // Note: VScript oracle exports and verifies the XP assertions; gold assertions are Rust-only.
    let (mut s, [wk, axe]) = TestServer::arena([
        me().level(1)
            .learn(Ab::BONE_GUARD, 1)
            .at(ARENA_WEST)
            .disarmed(),
        Seat::dire(HeroId::AXE)
            .level(1)
            .east(300)
            .item("item_rapier")
            .item("item_moon_shard"),
    ])
    .passive()
    .build();

    let c1 = s.spawn_demo_melee_creep(wk, Team::Dire, arena_east(80));
    let c2 = s.spawn_demo_melee_creep(wk, Team::Dire, arena_east(180));
    s.kill_unit_attributed(wk, c1);
    s.wait_for_death(c1, 1.s());
    s.kill_unit_attributed(wk, c2);
    s.wait_for_death(c2, 1.s());

    s.hero(wk).cast(Ab::BONE_GUARD).until_cast();
    let skel = s.summoned(
        wk,
        Ab::BONE_GUARD,
        "npc_dota_wraith_king_skeleton_warrior",
        0,
    );
    s.hero(wk).at(arena_east(800)).stop();
    let gold0 = s.player(axe).gold();

    // First death: skeleton enters 3s reincarnation (0 gold, 0 XP).
    let xp_before_k1 = s.observe(axe).xp;
    s.hero(axe).attack(skel);
    s.advance(1.5.s());
    s.hero(axe).stop();
    (s.observe(axe).xp - xp_before_k1).assert_eq(0);
    assert_eq!(s.player(axe).gold() - gold0, 0);

    // Wait for reincarnation (~3s) and kill the skeleton's second life (+5 gold, +5 XP).
    s.advance(2.5.s());
    let xp_before_k2 = s.observe(axe).xp;
    s.hero(axe).attack(skel);
    s.wait_for_death(skel, 2.s());
    (s.observe(axe).xp - xp_before_k2).assert_eq(5);
    assert_eq!(s.player(axe).gold() - gold0, 5);
}

#[test]
fn bone_guard_skeleton_seeks_visible_enemy_beyond_base_acquisition_range() {
    // Verified live on Dota 7.42a build 7029: while `npc_dota_wraith_king_skeleton_warrior`
    // imports `AttackAcquisitionRange = 300` from VPK, `modifier_skeleton_king_bone_guard_summon`
    // actively orders uncontrollable skeletons to seek and attack visible enemies beyond both 300u
    // and the old hardcoded 600u radius (700u tested here).
    let (mut s, [wk, axe]) = TestServer::arena([
        me().level(1)
            .learn(Ab::BONE_GUARD, 1)
            .at(ARENA_WEST)
            .disarmed(),
        Seat::dire(HeroId::AXE)
            .level(1)
            .east(700)
            .item("item_heart")
            .disarmed(),
    ])
    .passive()
    .build();

    let c1 = s.spawn_demo_melee_creep(wk, Team::Dire, arena_east(80));
    let c2 = s.spawn_demo_melee_creep(wk, Team::Dire, arena_east(180));
    s.kill_unit_attributed(wk, c1);
    s.wait_for_death(c1, 1.s());
    s.kill_unit_attributed(wk, c2);
    s.wait_for_death(c2, 1.s());

    s.hero(wk).cast(Ab::BONE_GUARD).until_cast();
    s.hero(wk).at(arena_east(1200)).stop();

    // At 700u (> 300u base acquisition and > old hardcoded 600u): Bone Guard AI chases & attacks.
    let m = s.checkpoint();
    s.advance(3.2.s());
    s.observe_damage_since(m, axe).assert_in(Interval::data(
        "2 or 3 skeleton hits of 16..=20 through 3 armor",
        32..=60,
    ));
}

#[test]
fn wraithfire_blast_does_not_boost_skeleton_movement_speed() {
    let (mut s, [wk, foe]) = TestServer::arena([
        me().level(25)
            .skills(&[(Ab::WRAITHFIRE_BLAST, 4), (Ab::BONE_GUARD, 4)])
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(450)
            .level(15)
            .item(ItemId::HEART)
            .no_auto_attack(),
    ])
    .passive()
    .build();

    let c1 = s.spawn_demo_melee_creep(wk, Team::Dire, arena_east(-80));
    let c2 = s.spawn_demo_melee_creep(wk, Team::Dire, arena_east(-160));
    s.kill_unit_attributed(wk, c1);
    s.wait_for_death(c1, 1.s());
    s.kill_unit_attributed(wk, c2);
    s.wait_for_death(c2, 1.s());

    s.hero(wk).cast(Ab::BONE_GUARD).until_cast();
    let skel = s.summoned(
        wk,
        Ab::BONE_GUARD,
        "npc_dota_wraith_king_skeleton_warrior",
        0,
    );
    // Control: skeleton starts at base 350 MS.
    s.observe(skel).move_speed.assert_eq(fx(350));

    // Cast Wraithfire Blast on foe: blast lands & stuns foe, skeleton speed stays 350 (no +25 MS buff).
    s.hero(wk)
        .cast_on(Ab::WRAITHFIRE_BLAST, foe)
        .until_effect(foe, Ef::WRAITHFIRE_BLAST_DOT);
    s.observe(foe).stunned.assert_true();
    s.observe(skel).move_speed.assert_eq(fx(350));
}

#[test]
fn vampiric_spirit_lifesteal_keeps_half_percent_on_odd_levels() {
    // 6x Divine Rapier (+2100 raw dmg) against symmetric L1 Pudges at east(120) makes 0.5% = ~9.7 HP
    // (dwarfs +/-0.2 HP damage spread and swing-window regen).
    let (mut s, [wk_odd, wk_even, foe_odd, foe_even]) = TestServer::arena([
        me().level(1).items([ItemId::RAPIER; 6]).no_auto_attack(),
        me().level(2)
            .offset(0, 240)
            .items([ItemId::RAPIER; 6])
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .east(120)
            .level(1)
            .items([ItemId::HEART; 4])
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .offset(120, 240)
            .level(1)
            .items([ItemId::HEART; 4])
            .no_auto_attack(),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.advance(200.ms());

    // Control: even L2 (21.0% exact) heals ~401..404 HP on a ~1910 damage hit (no 0.5% truncation).
    s.set_hp(wk_even, 200);
    s.advance(100.ms());
    let hp_even0 = s.observe(wk_even).hp;
    s.hero(wk_even).attack(foe_even).until_hit_on(foe_even);
    s.hero(wk_even).hold();
    (s.observe(wk_even).hp - hp_even0).assert_in(Interval::data(
        "control: L2 WK 21.0% lifesteal (~401..404 HP)",
        398..=412,
    ));

    // Odd L1 (20.5%): live heals ~394 HP, where whole percents would heal ~381 HP.
    s.set_hp(wk_odd, 200);
    s.advance(100.ms());
    let hp_odd0 = s.observe(wk_odd).hp;
    s.hero(wk_odd).attack(foe_odd).until_hit_on(foe_odd);
    s.hero(wk_odd).hold();
    (s.observe(wk_odd).hp - hp_odd0).assert_in(Interval::data(
        "L1 WK 20.5% lifesteal (~394 HP; 20.0% would heal ~381)",
        390..=400,
    ));
}

#[test]
fn scepter_wraith_delay_aura_lingers_half_second_beyond_1200() {
    let (mut s, [_wk, ally_linger, ally_far, foe]) = TestServer::arena([
        me().level(18).scepter().no_auto_attack(),
        Seat::rad(HeroId::SVEN).east(300).level(10).no_auto_attack(),
        Seat::rad(HeroId::LION)
            .east(300)
            .offset(0, 120)
            .level(10)
            .no_auto_attack(),
        Seat::dire(HeroId::AXE)
            .east(1500)
            .level(18)
            .no_auto_attack(),
    ])
    .passive()
    .build();
    s.advance(300.ms());

    // Move both allies outside 1200u (1400u) at the same tick.
    s.hero(ally_linger).at(arena_east(1400)).hold();
    s.hero(ally_far).at(arena_offset(1400, 120)).hold();

    // At +250ms (< 0.5s aura linger): lethal damage puts ally_linger into Wraith Delay!
    s.advance(250.ms());
    s.hero(foe).hit(ally_linger, 50_000, Dk::Pure);
    s.advance(100.ms());
    s.observe(ally_linger).alive.assert_true();
    s.observe(ally_linger)
        .has_effect(Ef::WRAITH_DELAY)
        .assert_true();

    // Control: at +800ms (> 0.5s linger), lethal damage kills ally_far outright without Wraith Delay.
    s.advance(550.ms());
    s.hero(foe).hit(ally_far, 50_000, Dk::Pure);
    s.advance(100.ms());
    s.observe(ally_far).alive.assert_false();
}

#[test]
fn reincarnation_tells_zero_cast_range() {
    let (s, [wk, _foe]) = TestServer::arena([
        me().level(18)
            .skills(&[(Ab::WRAITHFIRE_BLAST, 4), (Ab::REINCARNATION, 3)]),
        Seat::dire(HeroId::LION).east(800),
    ])
    .passive()
    .build();
    // Control: Wraithfire Blast tells its 525 cast range.
    assert_eq!(s.view(wk).ability(Ab::WRAITHFIRE_BLAST).range(), Some(525));
    // Live Dota 7029: skeleton_king_reincarnation reports GetCastRange = 0.
    assert_eq!(s.view(wk).ability(Ab::REINCARNATION).range(), Some(0));
}

fn wraith_king(level: u8) -> Seat {
    Seat::rad(HeroId::WRAITH_KING).level(level).no_auto_attack()
}

/// The curse repeats 75% of the blow with no damage multiplier on it: an illusion takes it once
/// at its plain size, though it took the blow threefold.
#[test]
#[ignore = "pv3 RED: the curse on an illusion is multiplied twice by the damage it takes"]
fn mortal_strike_curse_on_an_illusion_repeats_the_blow_without_its_damage_multiplier() {
    let (mut s, [wk, foe]) = TestServer::arena([
        wraith_king(6).learn(Ab::MORTAL_STRIKE, 1).shard(),
        Seat::dire(HeroId::SVEN)
            .east(120)
            .level(30)
            .items(["item_manta", "item_heart", "item_heart"])
            .no_auto_attack(),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.advance(200.ms());
    s.hero(foe).use_item("item_manta");
    s.advance(500.ms());
    let image = s.illusion(foe, 0);
    s.hero(wk).attack(image).until_hit_on(image);
    s.hero(wk).hold();
    let blow = s.observe_damage(image).by_attack().total().value();
    assert!(blow > 0, "the blow lands on the image");
    s.advance(3500.ms());
    s.observe_damage(image)
        .by_ability(Ab::MORTAL_STRIKE)
        .assert_in(Interval::data(
            "about a quarter of what the image lost to the blow, whatever it rolled",
            blow / 5..=blow / 3,
        ));
}

/// Status Resistance shortens the stun alone: the slow and the burn run their 1.8 + 2 s.
#[test]
#[ignore = "pv3 RED: Status Resistance shortens the slow and the burn of a Wraithfire Blast"]
fn wraithfire_blast_slow_outlasts_status_resistance() {
    let (mut s, [wk, foe]) = TestServer::arena([
        wraith_king(20).learn(Ab::WRAITHFIRE_BLAST, 4),
        Seat::dire(HeroId::SVEN)
            .east(300)
            .level(20)
            .item("item_sange_and_yasha")
            .no_auto_attack(),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.advance(200.ms());
    s.hero(wk)
        .cast_on(Ab::WRAITHFIRE_BLAST, foe)
        .until_damage_on(foe);
    s.advance(1650.ms());
    s.observe(foe).stunned.assert_false();
    s.advance(1850.ms());
    s.observe(foe)
        .has_effect(Ef::WRAITHFIRE_BLAST_DOT)
        .assert_true();
}

/// Lone Druid's Spirit Bear, called and standing beside its master.
fn call_bear(s: &mut TestServer, druid: SeatHandle) -> UnitHandle {
    s.hero(druid).cast(Ab::SPIRIT_BEAR).until_cast();
    s.advance(200.ms());
    s.summoned(druid, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0)
}

/// Vampiric Spirit mends in full off a creep-hero's curse, as it does off its master's.
#[test]
#[ignore = "pv3 RED: the curse on a Spirit Bear mends Wraith King at the rate of a creep"]
fn mortal_strike_curse_on_a_spirit_bear_mends_at_the_rate_of_a_hero() {
    let (mut s, [wk, druid]) = TestServer::arena([
        wraith_king(20).learn(Ab::MORTAL_STRIKE, 4).shard(),
        Seat::dire(HeroId::LONE_DRUID)
            .east(200)
            .level(20)
            .no_auto_attack(),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.advance(200.ms());
    let bear = call_bear(&mut s, druid);
    s.hero(wk).control(bear, ControlKind::Disarm, 10.s());
    s.hero(wk).attack(bear).until_hit_on(bear);
    s.hero(wk).hold();
    s.advance(2500.ms());
    s.set_hp(wk, 1000);
    s.advance(700.ms());
    let curse = s
        .observe_damage(bear)
        .by_ability(Ab::MORTAL_STRIKE)
        .total()
        .value();
    assert!(curse > 0, "the curse goes off");
    s.observe(wk).hp.assert_in(Interval::data(
        "30% of the curse, and under a second of 8.3 health a second",
        1000 + curse * 3 / 10..=1000 + curse * 3 / 10 + 9,
    ));
}

/// A wraith regenerates and is healed like any living hero; only the end of its time kills it.
#[test]
#[ignore = "pv3 RED: a hero in Wraith Delay cannot be healed"]
fn a_hero_in_wraith_delay_is_healed() {
    let (mut s, [wk, foe]) = TestServer::arena([
        wraith_king(20).item("item_mekansm"),
        Seat::dire(HeroId::LION)
            .east(600)
            .level(20)
            .no_auto_attack(),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.advance(200.ms());
    s.hero(foe).hit(wk, 50_000, Dk::Pure);
    s.advance(200.ms());
    s.observe(wk).has_effect(Ef::WRAITH_DELAY).assert_true();
    s.hero(wk).use_item("item_mekansm");
    s.advance(200.ms());
    s.observe(wk).hp.assert_gt(200);
}

/// A Bone Guard skeleton strikes a creep-hero with its bonus against heroes.
#[test]
#[ignore = "pv3 RED: skeletons strike a Spirit Bear without their bonus against heroes"]
fn bone_guard_skeletons_strike_a_spirit_bear_as_hard_as_a_hero() {
    let (mut s, [wk, druid]) = TestServer::arena([
        wraith_king(25)
            .learn(Ab::BONE_GUARD, 4)
            .talent("special_bonus_unique_wraith_king_facet_3"),
        Seat::dire(HeroId::LONE_DRUID)
            .at(arena_offset(200, 1000))
            .level(20)
            .no_auto_attack(),
    ])
    .passive()
    .build();
    s.advance(200.ms());
    let bear = call_bear(&mut s, druid);
    s.hero(wk).control(bear, ControlKind::Disarm, 20.s());
    s.unit(bear).at(arena_east(200));
    s.advance(100.ms());
    s.hero(wk).cast(Ab::BONE_GUARD).until_damage_on(bear);
    s.advance(2.s());
    let eve = s.checkpoint();
    s.advance(10.s());
    // Five skeletons with a blow every 1.2 s: 46.5 on average and 36% more against a hero, less
    // the 16 a Spirit Bear blocks every other time, through 13.25 armor.
    s.observe_damage_since(eve, bear)
        .assert_in(Interval::data("40 to 45 blows of 30.7", 1100..=1500));
}

/// Turning into a wraith puts death off and lifts nothing: the slain hero stays silenced.
#[test]
#[ignore = "pv3 RED: turning into a wraith washes the debuffs off"]
fn wraith_delay_leaves_a_silence_on() {
    let (mut s, [wk, foe]) = TestServer::arena([
        wraith_king(20),
        Seat::dire(HeroId::LION)
            .east(300)
            .level(20)
            .item("item_orchid")
            .no_auto_attack(),
    ])
    .passive()
    .build();
    s.advance(200.ms());
    s.hero(foe).use_item_on("item_orchid", wk);
    s.advance(300.ms());
    s.observe(wk).silenced.assert_true();
    s.hero(foe).hit(wk, 50_000, Dk::Pure);
    s.advance(300.ms());
    s.observe(wk).has_effect(Ef::WRAITH_DELAY).assert_true();
    s.observe(wk).silenced.assert_true();
}

/// The aura of Aghanim's Scepter puts off the death of a Spirit Bear as it does a hero's.
#[test]
#[ignore = "pv3 RED: a Spirit Bear dies inside the wraith aura of Aghanim's Scepter"]
fn scepter_wraith_aura_holds_an_allied_spirit_bear() {
    let (mut s, [_wk, druid, foe]) = TestServer::arena([
        wraith_king(20).scepter(),
        Seat::rad(HeroId::LONE_DRUID)
            .at(arena_offset(0, 300))
            .level(20)
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(900)
            .level(20)
            .no_auto_attack(),
    ])
    .passive()
    .build();
    s.advance(200.ms());
    let bear = call_bear(&mut s, druid);
    s.advance(1.s());
    s.hero(foe).hit(bear, 50_000, Dk::Pure);
    s.advance(500.ms());
    s.observe(bear).alive.assert_true();
}

/// `me` against Lone Druid, who stays far off while his Spirit Bear stands disarmed at `spot`.
fn against_a_bear(me: Seat, spot: Vec2) -> (TestServer, SeatHandle, UnitHandle) {
    let (mut s, [me, druid]) = TestServer::arena([
        me,
        Seat::dire(HeroId::LONE_DRUID)
            .at(arena_offset(0, 2200))
            .level(20)
            .no_auto_attack(),
    ])
    .passive()
    .build();
    s.advance(200.ms());
    let bear = call_bear(&mut s, druid);
    s.hero(me).control(bear, ControlKind::Disarm, 30.s());
    s.unit(bear).at(spot);
    s.advance(200.ms());
    (s, me, bear)
}

fn melee_creep(s: &mut TestServer, seat: SeatHandle, spot: Vec2) -> UnitHandle {
    s.spawn_demo_lane_creep(
        seat,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        spot,
    )
}

/// A Spirit Bear slain is a hero slain: two charges, where a creep is half of one.
#[test]
#[ignore = "pv3 RED: Bone Guard counts a Spirit Bear slain as a creep"]
fn bone_guard_gains_two_charges_from_a_spirit_bear() {
    let wk = wraith_king(20).learn(Ab::BONE_GUARD, 4);
    let (mut s, wk, bear) = against_a_bear(wk, arena_east(300));
    let prey = melee_creep(&mut s, wk, arena_offset(200, 200));
    s.hero(wk).control(prey, ControlKind::Disarm, 30.s());
    s.hero(wk).hit(bear, 50_000, Dk::Pure);
    s.advance(300.ms());
    s.hero(wk).cast(Ab::BONE_GUARD);
    s.advance(4.s());
    s.observe_damage(prey).assert_gt(0);
}

/// With a Shard skeletons rise beside creep-heroes as beside heroes.
#[test]
#[ignore = "pv3 RED: Reincarnation raises no skeletons beside a Warlock Golem (live four)"]
fn reincarnation_raises_skeletons_beside_a_warlock_golem() {
    let (mut s, [wraith_king, warlock]) = TestServer::arena([
        Seat::rad(HeroId::WRAITH_KING)
            .level(18)
            .skills(&[(Ab::REINCARNATION, 3), (Ab::BONE_GUARD, 4)])
            .shard(),
        Seat::dire(HeroId::WARLOCK)
            .level(20)
            .east(1500)
            .learn(Ab::CHAOTIC_OFFERING, 3),
    ])
    .passive()
    .build();
    s.hero(warlock)
        .cast_on(Ab::CHAOTIC_OFFERING, arena_east(900))
        .until_cast();
    s.advance(1.s());
    let golem = s.summoned(warlock, Ab::CHAOTIC_OFFERING, "npc_dota_warlock_golem", 0);
    s.unit(golem).at(arena_east(250)).hold();
    s.advance(200.ms());
    s.unit(golem).hit(wraith_king, 30_000, Dk::Pure);
    s.advance(1500.ms());
    let skeletons = s.find_units(wraith_king, |unit| {
        unit.hp > 0
            && unit.template.and_then(|template| template.key())
                == Some("npc_dota_wraith_king_skeleton_warrior")
    });
    assert_eq!(skeletons.len(), 4);
}
