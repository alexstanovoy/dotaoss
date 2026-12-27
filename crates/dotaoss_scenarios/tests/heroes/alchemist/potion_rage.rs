//! Berserk Potion (`alchemist_berserk_potion`, Shard) and Chemical Rage (`alchemist_chemical_rage`)
//! tests: ranks, talents (L20R/L25L/L25R), transform stun/disjoint/dispel, BKB, illusions,
//! anti-heal, and Aegis reincarnation.

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_proto::{
    AbilityId as Ab, DamageKind, EffectId as Ef, Fixed, HeroId, ItemId, StatusFlags, TalentSlot,
    Team,
};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

use super::{alch_vs_sven, fx};

#[test]
fn berserk_potion_shard_targets_dispel_stats_duration_and_undispellable() {
    // Berserk Potion (Shard): mana 75 (L15 Alch INT 50 -> max mana 675 -> 600), CD 35s, range 800,
    // projectile 900, duration 15s, +30 MS, +40 HP regen, +50 AS, Basic Dispel on impact, pierces BKB,
    // undispellable (`Dispel::No`), friendly heroes and creeps only (rejects enemies).
    let (mut s, [alch, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::ALCHEMIST).level(15).shard(),
        Seat::rad(HeroId::SVEN)
            .level(1)
            .east(300)
            .items(["item_black_king_bar", "item_heart"]),
        Seat::dire(HeroId::LION)
            .level(6)
            .east(600)
            .skills(&[(Ab::EARTH_SPIKE, 1)])
            .item(ItemId::DIFFUSAL_BLADE),
    ])
    .passive()
    .build();
    let ally_creep = s.spawn_demo_melee_creep(alch, Team::Radiant, arena_east(200));
    s.advance(100.ms());
    s.observe(alch).max_mana.assert_eq(675);

    // 1. Rejects enemy target.
    s.hero(alch)
        .try_cast_on(Ab::BERSERK_POTION, foe)
        .expect_any_rejected();
    s.observe(alch)
        .ability(Ab::BERSERK_POTION)
        .cooldown
        .assert_eq(Duration::ZERO);

    // 2. Works on allied lane creep.
    s.hero(alch)
        .cast_on(Ab::BERSERK_POTION, ally_creep)
        .until_effect(ally_creep, Ef::BERSERK_POTION);
    s.observe(ally_creep)
        .has_effect(Ef::BERSERK_POTION)
        .assert_true();

    // 3. On allied hero slowed by Diffusal Blade: Basic Dispel removes slow, applies +30 MS (325->355).
    s.hero(alch).refresh_hero(true, true);
    s.hero(foe)
        .use_item_on(ItemId::DIFFUSAL_BLADE, ally)
        .until_cast();
    s.advance(100.ms());
    s.observe(ally)
        .move_speed
        .assert_in(Interval::data("Diffusal slowed Sven", fx(100)..=fx(250)));

    s.hero(alch)
        .cast_on(Ab::BERSERK_POTION, ally)
        .until_effect(ally, Ef::BERSERK_POTION);
    s.observe(alch)
        .mana
        .assert_in(Interval::data("L15 mana 675 - 75 + regen", 599..=604));
    s.observe(alch)
        .ability(Ab::BERSERK_POTION)
        .cooldown
        .assert_in(Interval::data("Berserk Potion CD 35s", 34.0.s()..=35.0.s()));
    s.observe(ally).move_speed.assert_eq(fx(355));

    // Undispellable by Basic Dispel.
    s.dispel(ally, false, true);
    s.observe(ally).has_effect(Ef::BERSERK_POTION).assert_true();

    // Self-cast on Alchemist at 200 HP: base L15 regen (6.25/s) + 40 Berserk Potion = 46.25/s -> +139 HP over 3.0s.
    s.hero(alch).refresh_hero(true, true);
    s.set_hp(alch, 200);
    s.advance(100.ms());
    let hp0 = s.observe(alch).hp;
    s.hero(alch)
        .cast_on(Ab::BERSERK_POTION, alch)
        .until_effect(alch, Ef::BERSERK_POTION);
    s.advance(3.0.s());
    (s.observe(alch).hp - hp0).assert_in(Interval::data(
        "Alch self Berserk Potion +40 + 6.25 base regen over 3.0s (~139 HP)",
        134..=146,
    ));

    // 4. Pierces ally BKB.
    s.hero(alch).refresh_hero(true, true);
    s.hero(ally).use_item("item_black_king_bar").until_cast();
    s.observe(ally).debuff_immune.assert_true();
    s.hero(alch).cast_on(Ab::BERSERK_POTION, ally).until_cast();
    s.advance(500.ms());
    s.observe(ally).has_effect(Ef::BERSERK_POTION).assert_true();
}

#[test]
fn berserk_potion_does_not_dispel_stun_on_ally() {
    // Berserk Potion applies Basic Dispel only — cannot remove Lion Earth Spike stun.
    // Place Alchemist off the Lion->Sven line (y=+250) so Earth Spike stuns Sven only.
    let (mut s, [alch, ally, lion]) = TestServer::arena([
        Seat::rad(HeroId::ALCHEMIST)
            .level(15)
            .offset(0, 250)
            .shard(),
        Seat::rad(HeroId::SVEN).level(1).east(200),
        Seat::dire(HeroId::LION)
            .level(6)
            .east(450)
            .skills(&[(Ab::EARTH_SPIKE, 4)]),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(lion).cast_on(Ab::EARTH_SPIKE, ally).until_cast();
    s.wait_status(ally, StatusFlags::STUNNED);
    s.hero(alch)
        .cast_on(Ab::BERSERK_POTION, ally)
        .until_effect(ally, Ef::BERSERK_POTION);
    s.observe(ally).stunned.assert_true();
}

#[test]
fn chemical_rage_ranks_1_to_3_mana_cd_ms_regen_and_l25_talents() {
    // Chemical Rage: CD 60s, mana 50/75/100 (L30 Alch INT 77 -> max_mana 999), duration 30s,
    // transform 0.35s, MS +20/30/40 (+50 L25R TalentSlot::of::<7>()), HP regen +50/85/120 (+50 L25L TalentSlot::of::<6>()).
    // Base L30 Alchemist: STR 101 -> base regen = 0.25 + 10.1 = 10.35/s, MS 290.
    let (mut s, [alch, _]) = alch_vs_sven(30, &[(Ab::CHEMICAL_RAGE, 1)], 600);
    s.advance(100.ms());
    s.observe(alch).move_speed.assert_eq(fx(290));
    s.observe(alch).max_mana.assert_eq(999);

    let ranks = [(1, 50, 310, 50), (2, 75, 320, 85), (3, 100, 330, 120)];
    for (rank, mana_cost, exp_ms, bonus_regen) in ranks {
        if rank > 1 {
            s.hero(alch).learn(Ab::CHEMICAL_RAGE, 1);
        }
        s.hero(alch).refresh_hero(true, true);
        s.set_hp(alch, 200);
        s.hero(alch).cast(Ab::CHEMICAL_RAGE).until_cast();
        // Wait past 0.35s transformation so new rank buff replaces any previous rank!
        s.advance(450.ms());
        s.observe(alch).has_effect(Ef::CHEMICAL_RAGE).assert_true();
        s.observe(alch).mana.assert_in(Interval::data(
            &format!("R{rank} Chemical Rage mana 999 - {mana_cost} + 0.45s regen"),
            999 - mana_cost - 2..=999 - mana_cost + 4,
        ));
        s.observe(alch)
            .ability(Ab::CHEMICAL_RAGE)
            .cooldown
            .assert_in(Interval::data("Chemical Rage CD 60s", 59.0.s()..=60.0.s()));
        s.observe(alch).move_speed.assert_eq(fx(exp_ms));

        let hp0 = s.observe(alch).hp;
        s.advance(3.0.s());
        let expected_gain = (bonus_regen + 10) * 3;
        (s.observe(alch).hp - hp0).assert_in(Interval::data(
            &format!("R{rank} Chemical Rage 3.0s regen (~{expected_gain})"),
            expected_gain - 6..=expected_gain + 8,
        ));
    }

    // L30 allows learning both L25L (+50 regen -> 170) & L25R (+50 MS -> 380).
    s.hero(alch)
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<2>())
        .talent(TalentSlot::of::<4>())
        .talent(TalentSlot::of::<6>())
        .talent(TalentSlot::of::<7>())
        .refresh_hero(true, true);
    s.set_hp(alch, 200);
    s.hero(alch).cast(Ab::CHEMICAL_RAGE).until_cast();
    s.advance(450.ms());
    s.observe(alch).move_speed.assert_eq(fx(380));
    let hp_t = s.observe(alch).hp;
    s.advance(3.0.s());
    // (170 + 10.35) * 3 = 541 HP.
    (s.observe(alch).hp - hp_t).assert_in(Interval::data(
        "R3 + L25L Chemical Rage 3.0s regen (~541)",
        533..=550,
    ));
}

#[test]
fn chemical_rage_l25r_snapshots_movespeed_at_cast() {
    // Live Dota 7029 verified: learning L25R (+50 Chemical Rage MS) mid-buff does NOT change
    // active Chemical Rage MS (stays 330); recasting grants 380.
    let (mut s, [alch, _]) = alch_vs_sven(25, &[(Ab::CHEMICAL_RAGE, 3)], 600);
    s.advance(100.ms());
    s.hero(alch)
        .cast(Ab::CHEMICAL_RAGE)
        .until_effect(alch, Ef::CHEMICAL_RAGE);
    s.observe(alch).move_speed.assert_eq(fx(330));
    s.hero(alch)
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<2>())
        .talent(TalentSlot::of::<4>())
        .talent(TalentSlot::of::<7>());
    s.advance(100.ms());
    s.observe(alch).move_speed.assert_eq(fx(330));

    // Recast applies the new talent -> 380 MS.
    s.hero(alch).refresh_hero(true, true);
    s.hero(alch).cast(Ab::CHEMICAL_RAGE).until_cast();
    s.advance(450.ms());
    s.observe(alch).move_speed.assert_eq(fx(380));
}

#[test]
fn chemical_rage_transformation_stun_damage_dispel_disjoint_and_undispellable() {
    // 1. 0.35s transformation stuns Alchemist (NOT invulnerable: takes damage during transform!).
    // 2. Disjoints incoming Magic Missile on cast.
    // 3. Applies Basic Dispel on cast (removes Diffusal Blade slow).
    // 4. Chemical Rage buff is undispellable (`Dispel::No`).
    let (mut s, [alch, vs]) = TestServer::arena([
        Seat::rad(HeroId::ALCHEMIST)
            .level(18)
            .skills(&[(Ab::CHEMICAL_RAGE, 3)]),
        Seat::dire(HeroId::VENGEFUL_SPIRIT)
            .level(6)
            .east(550)
            .skills(&[(Ab::MAGIC_MISSILE, 1)])
            .item(ItemId::DIFFUSAL_BLADE),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(vs)
        .use_item_on(ItemId::DIFFUSAL_BLADE, alch)
        .until_cast();
    s.advance(100.ms());
    s.observe(alch)
        .move_speed
        .assert_in(Interval::data("Diffusal slow on Alch", fx(100)..=fx(240)));

    let m_mm = s.checkpoint();
    s.hero(vs).cast_on(Ab::MAGIC_MISSILE, alch).until_cast();
    s.advance(100.ms());
    s.hero(alch).cast(Ab::CHEMICAL_RAGE).until_cast();

    s.advance(166.ms());
    s.observe(alch).stunned.assert_true();
    s.observe(alch).invulnerable.assert_false();
    let m_hit = s.checkpoint();
    s.hero(vs).hit(alch, 100, DamageKind::Pure);
    s.advance(50.ms());
    s.observe_damage_since(m_hit, alch).assert_eq(100);

    s.wait_effect(alch, Ef::CHEMICAL_RAGE);
    s.advance(1.2.s());
    s.observe(alch).stunned.assert_false();
    s.observe(alch).move_speed.assert_eq(fx(330));
    s.observe_damage_since(m_mm, alch)
        .by_ability(Ab::MAGIC_MISSILE)
        .assert_eq(0);

    s.dispel(alch, false, true);
    s.observe(alch).has_effect(Ef::CHEMICAL_RAGE).assert_true();
}

#[test]
fn chemical_rage_manta_illusions_inherit_buff_and_movespeed() {
    // Manta Style (+6% MS in 7.42a) + R3 Chemical Rage (+40 flat MS): (290 + 40) * 1.06 = 349.8.
    // Manta illusions inherit Chemical Rage and match 349.8 MS.
    let (mut s, [alch, _]) = TestServer::arena([
        Seat::rad(HeroId::ALCHEMIST)
            .level(18)
            .skills(&[(Ab::CHEMICAL_RAGE, 3)])
            .item("item_manta"),
        Seat::dire(HeroId::SVEN).level(1).east(350),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(alch)
        .cast(Ab::CHEMICAL_RAGE)
        .until_effect(alch, Ef::CHEMICAL_RAGE);
    s.observe(alch).move_speed.assert_in(Interval::data(
        "(290 + 40) * 1.06 Manta = 349.8",
        Fixed::from_ratio(3495, 10)..=Fixed::from_ratio(3501, 10),
    ));

    s.hero(alch).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let ill = s.illusion(alch, 0);
    s.observe(ill).has_effect(Ef::CHEMICAL_RAGE).assert_true();
    s.observe(ill).move_speed.assert_in(Interval::data(
        "Manta illusion inherits Chemical Rage 349.8 MS",
        Fixed::from_ratio(3495, 10)..=Fixed::from_ratio(3501, 10),
    ));
}

#[test]
fn chemical_rage_regen_reduced_by_skadi_anti_heal() {
    // Eye of Skadi Cold Attack reduces enemy HP regen by 40% for 3.0s, cutting Chemical Rage's +120 HP/s regen.
    let (mut s, [alch, foe]) = TestServer::arena([
        Seat::rad(HeroId::ALCHEMIST)
            .level(18)
            .skills(&[(Ab::CHEMICAL_RAGE, 3)]),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(120)
            .item("item_skadi"),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(alch)
        .cast(Ab::CHEMICAL_RAGE)
        .until_effect(alch, Ef::CHEMICAL_RAGE);

    // Control: unreduced R3 regen over 2.0s = (120 + 7.15) * 2 = ~254 HP.
    s.set_hp(alch, 300);
    s.advance(100.ms());
    let hp_ctrl0 = s.observe(alch).hp;
    s.advance(2.0.s());
    (s.observe(alch).hp - hp_ctrl0).assert_in(Interval::data(
        "Unreduced R3 Chemical Rage 2.0s regen (~254)",
        246..=262,
    ));

    // Single Skadi hit applies 3.0s Cold Attack (-50% regen): 127.15 * 0.50 * 2 = ~127 HP over 2.0s.
    s.hero(foe).attack(alch).until_hit_on(alch);
    s.hero(foe).stop();
    s.set_hp(alch, 300);
    s.advance(100.ms());
    let hp_s0 = s.observe(alch).hp;
    s.advance(2.0.s());
    (s.observe(alch).hp - hp_s0).assert_in(Interval::data(
        "Eye of Skadi -50% regen cuts Chemical Rage 2.0s regen to ~127",
        120..=135,
    ));
}

#[test]
fn chemical_rage_bat_and_l20r_talent_recast_increase_attack_throughput() {
    // Behavioral BAT verification (oracle-clean):
    // L20 Alchemist vs high-HP Sven over 4.0s attacking:
    //   - Normal BAT 1.7s -> ~3-4 hits (~310..395 dmg)
    //   - R3 Chemical Rage BAT 1.0s -> ~5-6 hits (~470..560 dmg)
    //   - R3 + L20R TalentSlot::of::<5>() (-0.1s BAT -> 0.9s) RECAST -> ~6-7 hits (~550..660 dmg).
    let (mut s, [alch, foe]) = TestServer::arena([
        Seat::rad(HeroId::ALCHEMIST)
            .level(20)
            .skills(&[(Ab::CHEMICAL_RAGE, 3)]),
        Seat::dire(HeroId::SVEN).level(1).east(120).items([
            "item_heart",
            "item_heart",
            "item_heart",
        ]),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    let m_base = s.checkpoint();
    s.hero(alch).attack(foe);
    s.advance(4.0.s());
    s.hero(alch).stop();
    s.observe_damage_since(m_base, foe)
        .by_attack()
        .assert_in(Interval::data("Base BAT 1.7s over 4.0s", 300..=395));

    s.hero(alch)
        .cast(Ab::CHEMICAL_RAGE)
        .until_effect(alch, Ef::CHEMICAL_RAGE);
    let m_rage = s.checkpoint();
    s.hero(alch).attack(foe);
    s.advance(4.0.s());
    s.hero(alch).stop();
    s.observe_damage_since(m_rage, foe)
        .by_attack()
        .assert_in(Interval::data("R3 BAT 1.0s over 4.0s", 465..=565));

    // Learn L20R (-0.1s BAT -> 0.9s) and recast Chemical Rage so talent applies cleanly.
    s.hero(alch)
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<2>())
        .talent(TalentSlot::of::<5>())
        .refresh_hero(true, true);
    s.hero(alch).cast(Ab::CHEMICAL_RAGE).until_cast();
    s.advance(450.ms());
    let m_tal = s.checkpoint();
    s.hero(alch).attack(foe);
    s.advance(4.0.s());
    s.hero(alch).stop();
    s.observe_damage_since(m_tal, foe)
        .by_attack()
        .assert_in(Interval::data(
            "R3+L20R BAT 0.9s recast over 4.0s",
            550..=660,
        ));
}

#[test]
fn alchemist_aegis_reincarnation_clears_brew_and_chemical_rage() {
    // When Alchemist dies with Aegis while brewing Unstable Concoction and under Chemical Rage:
    // - Brewing cancels cleanly without self-detonating on respawn
    // - Chemical Rage ends on death.
    let (mut s, [alch, foe]) = TestServer::arena([
        Seat::rad(HeroId::ALCHEMIST)
            .level(18)
            .skills(&[(Ab::UNSTABLE_CONCOCTION, 4), (Ab::CHEMICAL_RAGE, 3)])
            .item("item_aegis"),
        Seat::dire(HeroId::SVEN).level(1).east(300),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(alch)
        .cast(Ab::CHEMICAL_RAGE)
        .until_effect(alch, Ef::CHEMICAL_RAGE);
    s.hero(alch)
        .cast(Ab::UNSTABLE_CONCOCTION)
        .until_effect(alch, Ef::UNSTABLE_CONCOCTION_BREW);
    s.advance(1.0.s());

    s.set_hp(alch, 50);
    s.hero(foe).hit(alch, 200, DamageKind::Pure);
    s.advance(6.5.s());
    s.observe(alch).alive.assert_true();
    s.observe(alch).stunned.assert_false();
    s.observe(alch)
        .has_effect(Ef::UNSTABLE_CONCOCTION_BREW)
        .assert_false();
    s.observe(alch).has_effect(Ef::CHEMICAL_RAGE).assert_false();
}
