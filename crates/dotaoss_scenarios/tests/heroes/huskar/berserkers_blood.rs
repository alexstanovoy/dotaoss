//! Berserker's Blood (E) nonlinear MR/regen/AS scaling, L20R talent, Break, and Shard Cauterize (build 7029).

use dotaoss_proto::{AbilityId as Ab, DamageKind, EffectId as Ef, HeroId, ItemId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer};

#[test]
fn berserkers_blood_nonlinear_mr_regen_l20r_talent_and_break() {
    // Build 7029 R4: max_as 320, max_mr 30%, max_hp_regen 70% of STR (+30% L20R -> 100% of STR),
    // nonlinear ratio^1.85 scaling peaking at 10% HP; disabled by Break!
    // L20 Huskar: STR = 22 + 19*3.4 = 86.6 (floor 86 -> 1920 HP), INT 18 (base MR 26.8%).
    //   At 100% HP: MR ~26.8% -> 400 Magical hit deals ~293 dmg.
    //   At 75% HP (~1440 HP): nonlinear ratio^1.85 -> ~29.3% MR -> 400 Magical hit deals ~283 dmg (NOT linear 33.4% = 266!).
    //   At <=10% HP (~150 HP): full +30% MR -> 1 - 0.732*0.70 = 48.76% MR -> 400 Magical hit deals ~205 dmg!
    //   At <=10% HP regen: 86 * 0.70 = 60.2/s (+8.6 STR = 68.8/s -> ~138 HP in 2s);
    //   With L20R (+30% -> 100% STR): 86 + 8.6 = 94.6/s (~189 HP in 2s);
    //   Broken at low HP: MR back to ~26.8% (~293 dmg), regen back to ~8.6/s (~17 HP in 2s)!
    let (mut s, [h, lion]) = TestServer::arena([
        Seat::rad(HeroId::HUSKAR)
            .level(20)
            .skills(&[(Ab::BERSERKERS_BLOOD, 4)])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(300)
            .level(1)
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. Without Shard, activating Berserker's Blood is rejected!
    s.hero(h)
        .try_cast(Ab::BERSERKERS_BLOOD)
        .expect_any_rejected();

    // 2. 100% HP: 400 Magical deals ~293.
    let m_full = s.checkpoint();
    s.hero(lion).hit(h, 400, DamageKind::Magical);
    s.advance(100.ms());
    s.observe_damage_since(m_full, h)
        .total()
        .assert_in(Interval::data(
            "100% HP Huskar 400 Magical damage",
            290..=296,
        ));

    // 3. 75% HP (1440 / 1920): nonlinear curve -> 400 Magical deals ~282..286!
    s.set_hp(h, 1440);
    s.advance(100.ms());
    let m_75 = s.checkpoint();
    s.hero(lion).hit(h, 400, DamageKind::Magical);
    s.advance(100.ms());
    s.observe_damage_since(m_75, h)
        .total()
        .assert_in(Interval::data(
            "75% HP Huskar nonlinear MR 400 Magical damage",
            279..=287,
        ));

    // 4. <=10% HP (150 HP): max +30% MR -> 400 Magical deals ~203..208; wait, give 190 HP -> 190 would drop to 0, use 200 Magical (~102 dmg)!
    s.set_hp(h, 180);
    s.advance(100.ms());
    let m_low = s.checkpoint();
    s.hero(lion).hit(h, 200, DamageKind::Magical);
    s.advance(100.ms());
    s.observe_damage_since(m_low, h)
        .total()
        .assert_in(Interval::data(
            "<=10% HP Huskar max MR 200 Magical damage",
            99..=105,
        ));

    // Low HP regen over 1.0s at 150 HP (R4 70% STR = ~69-76 HP/s).
    s.set_hp(h, 150);
    let hp_r4 = s.observe(h).hp;
    s.advance(1.s());
    (s.observe(h).hp - hp_r4).assert_in(Interval::data(
        "R4 Berserker's Blood low HP regen over 1s",
        66..=78,
    ));

    // L20R (+30% -> 100% STR = ~95 HP/s over 1.0s at 150 HP).
    s.hero(h).talent("special_bonus_unique_huskar_6");
    s.set_hp(h, 150);
    let hp_tal = s.observe(h).hp;
    s.advance(1.s());
    (s.observe(h).hp - hp_tal).assert_in(Interval::data(
        "R4+L20R Berserker's Blood low HP regen over 1s",
        88..=101,
    ));

    // 5. Break disables Berserker's Blood MR (~146 on 200 Magical) AND regen (~8-10 HP over 1s)!
    s.set_hp(h, 180);
    s.hero(h).break_passives(3.s());
    s.advance(100.ms());
    let hp_br = s.observe(h).hp;
    s.advance(1.s());
    (s.observe(h).hp - hp_br)
        .assert_in(Interval::data("Broken Huskar low HP regen over 1s", 7..=12));
    s.set_hp(h, 250);
    let m_br = s.checkpoint();
    s.hero(lion).hit(h, 200, DamageKind::Magical);
    s.advance(100.ms());
    s.observe_damage_since(m_br, h)
        .total()
        .assert_in(Interval::data(
            "Broken Huskar 200 Magical damage (base MR only)",
            144..=149,
        ));
}

#[test]
fn berserkers_blood_shard_cauterize_mr_cost_basic_dispel_3s_heal_and_bonus_per_debuff() {
    // Shard Cauterize: 20s CD, 30% current HP cost (Magical, reduced by MR -> Cloak reduces it further!),
    // Basic Dispel immediately, after 3.0s heals consumed HP + 3% max HP per dispelled debuff!
    let (mut s, [h, grim]) = TestServer::arena([
        Seat::rad(HeroId::HUSKAR)
            .level(20)
            .skills(&[(Ab::BERSERKERS_BLOOD, 4)])
            .shard()
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::GRIMSTROKE)
            .east(350)
            .level(7)
            .skills(&[(Ab::STROKE_OF_FATE, 4)])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. 0-debuff Cauterize at 1000 HP: pays 30% (300 raw * ~0.68 MR = ~205 HP drop), 20s CD, heals ~205 after 3s!
    s.set_hp(h, 1000);
    let hp_pre0 = s.observe(h).hp;
    s.hero(h).cast(Ab::BERSERKERS_BLOOD).until_cast();
    s.observe(h)
        .ability(Ab::BERSERKERS_BLOOD)
        .cooldown
        .assert_in(Interval::data("Shard Cauterize 20s CD", 19.5.s()..=20.s()));
    (hp_pre0 - s.observe(h).hp).assert_in(Interval::data(
        "Cauterize 30% current HP MR-reduced HP drop at 1000 HP",
        180..=220,
    ));
    // Wait 3.3s -> delayed heal fires!
    let hp_post_cost = s.observe(h).hp;
    s.advance(3.3.s());
    (s.observe(h).hp - hp_post_cost).assert_in(Interval::data(
        "Cauterize 0-debuff delayed heal + regen over 3.3s",
        220..=360,
    ));

    // 2. 1-debuff Cauterize (Grimstroke Stroke of Fate slow dispelled -> +3% max HP = +58 bonus heal!):
    s.hero(h).refresh_hero(true, true);
    s.hero(grim)
        .cast_on(Ab::STROKE_OF_FATE, ARENA_WEST)
        .until_effect(h, Ef::STROKE_OF_FATE_SLOW);
    s.set_hp(h, 1000);
    s.hero(h).cast(Ab::BERSERKERS_BLOOD).until_cast();
    s.observe(h)
        .has_effect(Ef::STROKE_OF_FATE_SLOW)
        .assert_false();
    let hp_1deb = s.observe(h).hp;
    s.advance(3.3.s());
    (s.observe(h).hp - hp_1deb).assert_in(Interval::data(
        "Cauterize 1-debuff delayed heal + regen over 3.3s",
        280..=430,
    ));

    // 3. Cloak x2 further reduces Cauterize's 30% HP cost!
    s.hero(h)
        .item(ItemId::CLOAK)
        .item(ItemId::CLOAK)
        .refresh_hero(true, true);
    s.set_hp(h, 1000);
    let hp_pre_clk = s.observe(h).hp;
    s.hero(h).cast(Ab::BERSERKERS_BLOOD).until_cast();
    (hp_pre_clk - s.observe(h).hp).assert_in(Interval::data(
        "Cauterize HP drop reduced by 2x Cloak MR",
        110..=165,
    ));
}

#[test]
#[ignore = "pv3 RED: Berserker's Blood skips illusions (!wearer.illusion), denying low-HP Manta illusions its HP regen and attack speed: live 120 HP over 2s and 175..195 attack dmg over 3s, dotaoss 16 HP and 65 dmg"]
fn berserkers_blood_manta_illusion_gains_attack_speed_and_regen_at_low_hp() {
    // Live Dota 7029: Huskar's Manta illusions inherit Berserker's Blood attack speed and HP
    // regeneration as their HP drops (though not its bonus magic resistance).
    // L15 Huskar + Manta: STR = 22 + 14*3.4 + 10 = 79.6 -> 79 STR (max_hp ~1780).
    //   Full-HP illusion regen: ~8.4 HP/s (~17 HP over 2s).
    //   10%-HP illusion regen (R4 70% STR = +55.3 HP/s -> ~64 HP/s): ~128 HP over 2s!
    let (mut s, [h, foe]) = TestServer::arena([
        Seat::rad(HeroId::HUSKAR)
            .level(15)
            .skills(&[(Ab::BERSERKERS_BLOOD, 4)])
            .items([ItemId::MANTA])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LINA)
            .east(350)
            .level(1)
            .items([ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(h).use_item(ItemId::MANTA).until_cast();
    s.advance(250.ms());
    let ill0 = s.illusion(h, 0);
    let ill1 = s.illusion(h, 1);
    s.hero(h).destroy(ill1);
    s.unit(ill0).stop();
    s.advance(100.ms());

    // Control: full-HP illusion regens base + STR only (~17 HP over 2s).
    s.unit(ill0).set_vitals(Some(1400), None);
    let hp_hi = s.observe(ill0).hp;
    s.advance(2.s());
    (s.observe(ill0).hp - hp_hi).assert_in(Interval::data(
        "High-HP Huskar Manta illusion regen over 2s (~17..26 HP)",
        14..=30,
    ));

    // Low-HP (10% HP = 180) illusion gains full Berserker's Blood HP regen (~64 HP/s -> ~125 HP over 2s)!
    s.unit(ill0).set_vitals(Some(180), None);
    let hp_lo = s.observe(ill0).hp;
    s.advance(2.s());
    (s.observe(ill0).hp - hp_lo).assert_in(Interval::data(
        "Low-HP Huskar Manta illusion Berserker's Blood regen over 2s (~125 HP)",
        105..=140,
    ));

    // Low-HP illusion also gains Berserker's Blood attack speed (~491 AS vs ~179 AS -> ~9 hits in 3s
    // vs ~3 hits at base AS)!
    s.unit(ill0).set_vitals(Some(180), None);
    let m_atk = s.checkpoint();
    s.unit(ill0).attack(foe);
    s.advance(3.s());
    s.unit(ill0).stop();
    // L15 Huskar + Manta ranged illusion deals 28% damage vs Lina 3.5 armor (~20/hit):
    // 3 hits at base AS ~60 dmg; 8..10 hits with Berserker's Blood AS ~160..210 dmg!
    s.observe_damage_since(m_atk, foe)
        .by_attack()
        .assert_in(Interval::data(
            "Low-HP Huskar Manta illusion boosted AS attack damage over 3s (~175)",
            140..=230,
        ));
}
