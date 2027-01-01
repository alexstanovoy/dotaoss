//! Berserker's Rage, Fervor, and Battle Trance E2E scenarios for Troll Warlord (Dota 7.42a build 7029).

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_proto::{
    AbilityId as Ab, ControlKind, DamageKind as Dk, EffectId as Ef, EventKind, Fixed, HeroId,
    Inflictor, ItemId, TalentSlot, Vec2,
};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, SeatSpec, TestServer, UnitHandle,
    arena_east, arena_offset,
};

use super::{fx, me};

// =============================================================================
// Section D: Berserker's Rage (Melee MS, Ensnare, Ranged Maim, Break) & Fervor
// =============================================================================

#[test]
fn berserkers_rage_ranks_l10l_break_ensnare_bkb_and_maim() {
    let (mut s, [troll, foe]) = TestServer::arena([
        me().level(25).no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(120)
            .level(1)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .item("item_platemail")
            .item("item_black_king_bar")
            .no_auto_attack(),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.advance(200.ms());

    // Berserker's Rage R1..R4 melee MS (+15/20/25/30 -> 305/310/315/320) + L10L (+20 -> 340).
    s.hero(troll).cast(Ab::SWITCH_STANCE);
    s.advance(200.ms());
    for &ms in &[305, 310, 315, 320] {
        s.hero(troll).learn(Ab::BERSERKERS_RAGE, 1);
        s.advance(100.ms());
        s.observe(troll).move_speed.assert_eq(fx(ms));
    }
    s.hero(troll).talent(TalentSlot::of::<0>());
    s.advance(100.ms());
    s.observe(troll).move_speed.assert_eq(fx(340));

    // Break disables Berserker's Rage melee MS (returns to 290), restores after Break expires.
    s.hero(foe).control(troll, ControlKind::Break, 2.s());
    s.advance(200.ms());
    s.observe(troll).move_speed.assert_eq(fx(290));
    s.advance(2.2.s());
    s.observe(troll).move_speed.assert_eq(fx(340));

    // Melee Ensnare pierces BKB, roots enemy, and is Basic-dispellable.
    s.hero(troll).item("item_moon_shard");
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.hero(troll)
        .attack(foe)
        .until_effect(foe, Ef::BERSERKERS_RAGE_ENSNARE);
    s.hero(troll).hold();
    s.observe(foe).rooted.assert_true();
    s.dispel(foe, false, false);
    s.advance(100.ms());
    s.observe(foe).rooted.assert_false();

    // Switch to Ranged: Maim procs through BKB, deals 25 Physical (~15 after Platemail armor,
    // unamplified by Kaya), slows MS -32% (290 -> 197.2), and is Basic-dispellable.
    s.advance(6.5.s());
    s.hero(troll).item(ItemId::KAYA).cast(Ab::SWITCH_STANCE);
    s.advance(200.ms());
    s.hero(foe)
        .refresh_hero(true, true)
        .use_item("item_black_king_bar")
        .until_cast();
    s.advance(100.ms());
    let m_maim = s.checkpoint();
    s.hero(troll)
        .attack(foe)
        .until_effect(foe, Ef::BERSERKERS_RAGE_MAIM);
    s.hero(troll).hold();
    s.observe_damage_since(m_maim, foe)
        .by_ability(Ab::BERSERKERS_RAGE)
        .assert_eq(15);
    s.observe(foe).move_speed.assert_in(Interval::data(
        "Maim R4 -32% MS on 290 = 197.2",
        Fixed::from_ratio(1970, 10)..=Fixed::from_ratio(1974, 10),
    ));
    s.dispel(foe, false, false);
    s.advance(100.ms());
    s.observe(foe).move_speed.assert_eq(fx(290));
}

#[test]
fn fervor_stacking_cap_target_switch_reset_l15r_and_shard_extra_attacks() {
    let (mut s, [troll, foe, foe2]) = TestServer::arena([
        me().level(25)
            .learn(Ab::FERVOR, 4)
            .item("item_moon_shard")
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(150)
            .level(1)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .item("item_platemail")
            .no_auto_attack(),
        Seat::dire(HeroId::CRYSTAL_MAIDEN)
            .east(350)
            .level(15)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .no_auto_attack(),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.advance(200.ms());

    // Baseline L25 + Moon Shard (+140 AS) armor = 24.31.
    // Hit 1 on target = 0 stacks (24.31), Hit 2 = 1 stack (+30 AS -> +1.0 armor = 25.31),
    // continuous attacking for 4.0s (>15 hits) caps at 10 stacks (+300 AS -> +10.0 armor = 34.31).
    s.observe(troll).armor.assert_in(Interval::data(
        "Fervor 0 stacks baseline armor (24.31)",
        Fixed::from_ratio(2428, 100)..=Fixed::from_ratio(2434, 100),
    ));
    s.hero(troll).attack(foe).until_hit_on(foe);
    s.hero(troll).hold();
    s.advance(100.ms());
    s.observe(troll).armor.assert_in(Interval::data(
        "Fervor hit 1 = 0 stacks (24.31)",
        Fixed::from_ratio(2428, 100)..=Fixed::from_ratio(2434, 100),
    ));
    s.hero(troll).attack(foe).until_hit_on(foe);
    s.hero(troll).hold();
    s.advance(100.ms());
    s.observe(troll).armor.assert_in(Interval::data(
        "Fervor hit 2 = 1 stack (+30 AS -> 25.31)",
        Fixed::from_ratio(2528, 100)..=Fixed::from_ratio(2534, 100),
    ));
    s.hero(troll).attack(foe);
    s.advance(5.5.s());
    s.hero(troll).hold();
    s.advance(100.ms());
    s.observe(troll).armor.assert_in(Interval::data(
        "Fervor capped at 10 stacks (+300 AS -> 34.31)",
        Fixed::from_ratio(3428, 100)..=Fixed::from_ratio(3434, 100),
    ));

    // L15R (+4 AS/stack -> 10*34 = +340 AS -> +11.33 armor = 35.64 after attacking).
    s.hero(troll).talent(TalentSlot::of::<3>());
    s.hero(troll).attack(foe).until_hit_on(foe);
    s.hero(troll).hold();
    s.advance(100.ms());
    s.observe(troll).armor.assert_in(Interval::data(
        "Fervor L15R 10 stacks (+340 AS -> 35.64)",
        Fixed::from_ratio(3561, 100)..=Fixed::from_ratio(3567, 100),
    ));

    // Target switch resets Fervor to 0 stacks (24.31).
    s.hero(troll).attack(foe2).until_hit_on(foe2);
    s.hero(troll).hold();
    s.advance(100.ms());
    s.observe(troll).armor.assert_in(Interval::data(
        "Fervor target switch resets to 0 stacks (24.31)",
        Fixed::from_ratio(2428, 100)..=Fixed::from_ratio(2434, 100),
    ));

    // Shard Fervor procs extra ranged attacks against nearby `foe2` while Melee Troll attacks `foe`!
    s.hero(troll).shard().cast(Ab::SWITCH_STANCE);
    s.advance(200.ms());
    s.hero(foe).refresh_hero(true, true);
    s.hero(foe2).refresh_hero(true, true);
    let m_sh = s.checkpoint();
    s.hero(troll).attack(foe);
    s.advance(3.5.s());
    s.hero(troll).hold();
    s.advance(500.ms());
    s.observe_damage_since(m_sh, foe2).assert_in(Interval::data(
        "1..7 chance-based Shard procs on nearby foe2 (dotaoss 372 / live 387)",
        60..=600,
    ));
}

#[test]
fn fervor_l15r_talent_updates_existing_stacks_immediately() {
    let (mut s, [troll, foe]) = TestServer::arena([
        me().level(25)
            .learn(Ab::FERVOR, 4)
            .item("item_moon_shard")
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(150)
            .level(1)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .item("item_platemail")
            .no_auto_attack(),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.advance(200.ms());

    s.hero(troll).attack(foe);
    s.advance(5.5.s());
    s.hero(troll).hold();
    s.advance(100.ms());

    // Control: 10 stacks before L15R = 34.31 armor in both engines.
    s.observe(troll).armor.assert_in(Interval::data(
        "10 Fervor stacks before L15R (34.31)",
        Fixed::from_ratio(3428, 100)..=Fixed::from_ratio(3434, 100),
    ));

    // Learn L15R WITHOUT attacking again: live Dota immediately recalculates (+40/30 = +1.333 -> 35.64);
    // dotaoss stays stale at 34.31 until the next hit lands.
    s.hero(troll).talent(TalentSlot::of::<3>());
    s.advance(100.ms());
    s.observe(troll).armor.assert_in(Interval::data(
        "10 Fervor stacks immediately after learning L15R (35.64)",
        Fixed::from_ratio(3561, 100)..=Fixed::from_ratio(3567, 100),
    ));
}

#[test]
fn fervor_existing_stacks_are_disabled_by_break() {
    let (mut s, [troll, foe]) = TestServer::arena([
        me().level(25)
            .learn(Ab::FERVOR, 4)
            .item("item_moon_shard")
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(150)
            .level(1)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .item("item_platemail")
            .no_auto_attack(),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.advance(200.ms());

    s.hero(troll).attack(foe);
    s.advance(5.5.s());
    s.hero(troll).hold();
    s.advance(100.ms());

    // Control: 10 Fervor stacks active before Break (34.31 armor in both engines).
    s.observe(troll).armor.assert_in(Interval::data(
        "10 Fervor stacks before Break (34.31)",
        Fixed::from_ratio(3428, 100)..=Fixed::from_ratio(3434, 100),
    ));

    // Apply Break: live Dota disables existing Fervor AS immediately (armor drops -10.0 to 24.31);
    // dotaoss leaves existing Fervor stacks active (34.31).
    s.hero(foe).control(troll, ControlKind::Break, 2.s());
    s.advance(200.ms());
    s.observe(troll).broken.assert_true();
    s.observe(troll).armor.assert_in(Interval::data(
        "Break disables existing Fervor stacks (armor drops to 24.31)",
        Fixed::from_ratio(2428, 100)..=Fixed::from_ratio(2434, 100),
    ));
}

// =============================================================================
// Section E: Battle Trance — Ranks, SR, L15L, L20R, L25L, Undying Floor, Culling
// =============================================================================

#[test]
fn battle_trance_ranks_sr_lifesteal_undying_culling_l20r_l25l_and_lock_states() {
    let (mut s, [troll, axe, ally_near, ally_far]) = TestServer::arena([
        me().level(25).no_auto_attack(),
        Seat::dire(HeroId::AXE)
            .east(250)
            .level(25)
            .learn(Ab::CULLING_BLADE, 3)
            .item("item_ghost")
            .item("item_shivas_guard")
            .item("item_rod_of_atos")
            .item("item_sheepstick")
            .item("item_orchid")
            .item(ItemId::HEART)
            .no_auto_attack(),
        Seat::rad(HeroId::LION)
            .at(arena_offset(0, 120))
            .level(10)
            .no_auto_attack(),
        Seat::rad(HeroId::SVEN)
            .at(arena_offset(-350, 0))
            .level(10)
            .no_auto_attack(),
    ])
    .passive()
    .build();
    s.advance(200.ms());

    // 1. R1..R3 cooldown (90/80/70s), mana (150), AS (+140/170/200 via Battle Stance armor!),
    //    MS (+30% -> 377), survives Strong buff dispel, expires at 6.5s.
    //    L25 AGI 103.2 -> 19.64 armor minus Axe's Shiva aura (-40 AS -> -1.333 armor) = 18.307 base.
    let base_armor = 18.307;
    for &(cd_s, bonus_as) in &[(90, 140), (80, 170), (70, 200)] {
        s.hero(troll)
            .learn(Ab::BATTLE_TRANCE, 1)
            .refresh_hero(true, true);
        s.hero(axe)
            .refresh_hero(true, true)
            .use_item("item_ghost")
            .until_cast();
        s.advance(100.ms());
        s.hero(troll).cast(Ab::BATTLE_TRANCE).until_cast();
        s.advance(200.ms());
        s.observe(troll).mana.assert_eq(369); // 519 - 150
        s.observe(troll)
            .ability(Ab::BATTLE_TRANCE)
            .cooldown
            .assert_in(Interval::data(
                "Battle Trance R1..R3 CD - 0.2s elapsed (±2 ticks)",
                Duration::from_millis((cd_s * 1000 - 300) as u64)
                    ..=Duration::from_millis((cd_s * 1000 - 100) as u64),
            ));
        let exp_lo = ((base_armor + f64::from(bonus_as) / 30.0) * 100.0) as i32 - 6;
        let exp_hi = exp_lo + 12;
        s.observe(troll).armor.assert_in(Interval::data(
            "Battle Trance AS increases Battle Stance armor (+140/+170/+200 / 30)",
            Fixed::from_ratio(exp_lo, 100)..=Fixed::from_ratio(exp_hi, 100),
        ));
        s.observe(troll).move_speed.assert_eq(fx(377));
        s.observe(troll).phased.assert_false();
        if cd_s == 70 {
            // R3: 25% Status Resistance shortens Rod of Atos 2.0s root -> 1.5s;
            // unlocked Battle Trance IS slowable by Shiva's Guard blast (377 -> 290);
            // Battle Trance survives Strong buff dispel!
            s.hero(axe).use_item("item_shivas_guard").until_cast();
            s.advance(1.1.s());
            s.observe(troll)
                .has_effect(Ef::SHIVAS_GUARD_BLAST)
                .assert_true();
            s.observe(troll).move_speed.assert_eq(fx(290));

            s.hero(axe)
                .use_item_on("item_rod_of_atos", troll)
                .until_effect(troll, Ef::ROD_OF_ATOS_DEBUFF);
            s.advance(1.2.s());
            s.observe(troll).rooted.assert_true();
            s.advance(500.ms());
            s.observe(troll).rooted.assert_false();

            s.dispel(troll, true, true);
            s.advance(100.ms());
            s.observe(troll).has_effect(Ef::BATTLE_TRANCE).assert_true();
            s.advance(4.0.s());
            s.observe(troll)
                .has_effect(Ef::BATTLE_TRANCE)
                .assert_false();
        } else {
            s.advance(6.7.s());
            s.observe(troll)
                .has_effect(Ef::BATTLE_TRANCE)
                .assert_false();
        }
    }

    // 2. L25L (`TalentSlot::of::<6>()`) cannot be cast while Hexed or Silenced, ONLY while Stunned
    //    (where it Strong-dispels the stun); L15L (`TalentSlot::of::<2>()`) extends duration to 7.5s;
    //    L20R (`TalentSlot::of::<5>()`) grants BATTLE_TRANCE_ALLY globally (near & far ally, AS only, no MS).
    s.hero(troll)
        .talent(TalentSlot::of::<2>())
        .talent(TalentSlot::of::<5>())
        .talent(TalentSlot::of::<6>())
        .refresh_hero(true, true);
    s.hero(axe).refresh_hero(true, true);

    s.hero(axe)
        .use_item_on("item_sheepstick", troll)
        .until_cast();
    s.advance(100.ms());
    s.observe(troll).hexed.assert_true();
    s.hero(troll)
        .try_cast(Ab::BATTLE_TRANCE)
        .expect_any_rejected();
    s.advance(200.ms());
    s.observe(troll)
        .has_effect(Ef::BATTLE_TRANCE)
        .assert_false();
    s.dispel(troll, true, false);

    s.hero(axe).use_item_on("item_orchid", troll).until_cast();
    s.advance(100.ms());
    s.observe(troll).silenced.assert_true();
    s.hero(troll)
        .try_cast(Ab::BATTLE_TRANCE)
        .expect_any_rejected();
    s.advance(200.ms());
    s.observe(troll)
        .has_effect(Ef::BATTLE_TRANCE)
        .assert_false();
    s.dispel(troll, true, false);

    s.hero(axe).control(troll, ControlKind::Stun, 4.s());
    s.advance(100.ms());
    s.observe(troll).stunned.assert_true();
    s.hero(troll).cast(Ab::BATTLE_TRANCE).until_cast();
    s.advance(200.ms());
    s.observe(troll).stunned.assert_false();
    s.observe(troll).phased.assert_true();
    s.observe(ally_near)
        .has_effect(Ef::BATTLE_TRANCE_ALLY)
        .assert_true();
    s.observe(ally_far)
        .has_effect(Ef::BATTLE_TRANCE_ALLY)
        .assert_true();
    s.observe(ally_near).move_speed.assert_eq(fx(290));

    // Locked Battle Trance is UNSLOWABLE under Shiva's Guard blast (stays 377 MS)!
    s.hero(axe).use_item("item_shivas_guard").until_cast();
    s.advance(1.1.s());
    s.observe(troll)
        .has_effect(Ef::SHIVAS_GUARD_BLAST)
        .assert_true();
    s.observe(troll).move_speed.assert_eq(fx(377));

    // 3. Immortal 1 HP floor vs 50,000 Pure damage, lifesteal heals back up via forced attacks,
    //    AND Axe Culling Blade R3 pierces the 1 HP floor and kills Troll!
    s.hero(axe).hit(troll, 50_000, Dk::Pure);
    s.advance(50.ms());
    s.observe(troll).alive.assert_true();
    s.observe(troll).hp.assert_in(Interval::data(
        "1 HP immortal floor (+0..150 immediate lifesteal hit)",
        1..=200,
    ));
    s.advance(1.5.s());
    s.observe(troll).hp.assert_in(Interval::data(
        "Battle Trance 80% lifesteal heals well above 1 HP",
        100..=2000,
    ));

    s.hero(axe).hit(troll, 50_000, Dk::Pure);
    s.hero(axe).cast_on(Ab::CULLING_BLADE, troll).until_cast();
    s.advance(200.ms());
    s.observe(troll).alive.assert_false();
}

#[test]
fn battle_trance_invulnerable_no_phase_switch_stance_bkb_and_post_expiry_death() {
    let (mut s, [troll, foe]) = TestServer::arena([
        me().level(7)
            .learn(Ab::BATTLE_TRANCE, 1)
            .item("item_black_king_bar")
            .no_auto_attack(),
        Seat::dire(HeroId::SVEN)
            .east(280)
            .level(15)
            .items([ItemId::HEART, ItemId::CYCLONE])
            .no_auto_attack(),
    ])
    .passive()
    .build();
    s.advance(200.ms());

    // Real invulnerable target (Eul's Cyclone, 2.5s) -> Battle Trance active, phased = false.
    s.hero(foe).use_item_on(ItemId::CYCLONE, foe).until_cast();
    s.hero(troll).cast(Ab::BATTLE_TRANCE).until_cast();
    s.advance(200.ms());
    s.observe(troll).has_effect(Ef::BATTLE_TRANCE).assert_true();
    s.observe(troll).phased.assert_false();

    // Target lands vulnerable after 2.5s Cyclone -> locks & phases; Switch Stance and BKB remain permitted!
    s.advance(2.6.s());
    s.observe(troll).phased.assert_true();
    s.hero(troll).cast(Ab::SWITCH_STANCE);
    s.hero(troll).use_item("item_black_king_bar").until_cast();
    s.advance(200.ms());
    s.observe(troll).debuff_immune.assert_true();

    // After Battle Trance expiry (6.5s total; ~3.5s left) and BKB expiry (9s), lethal Pure kills Troll.
    s.advance(4.0.s());
    s.observe(troll)
        .has_effect(Ef::BATTLE_TRANCE)
        .assert_false();
    s.advance(5.5.s());
    s.observe(troll).debuff_immune.assert_false();
    s.hero(foe).hit(troll, 50_000, Dk::Pure);
    s.advance(100.ms());
    s.observe(troll).alive.assert_false();
}

#[test]
fn battle_trance_gleipnir_scales_target_lock_range_900_to_975() {
    let (mut s, [troll, _foe]) = TestServer::arena([
        me().level(25).learn(Ab::BATTLE_TRANCE, 3).no_auto_attack(),
        Seat::dire(HeroId::AXE)
            .east(940)
            .level(15)
            .item(ItemId::HEART)
            .no_auto_attack(),
    ])
    .passive()
    .build();
    s.advance(200.ms());

    // Control without Gleipnir: Axe at 940u is outside bare 900u range -> phased = false in both.
    s.hero(troll).cast(Ab::BATTLE_TRANCE).until_cast();
    s.advance(200.ms());
    s.observe(troll).phased.assert_false();
    s.advance(6.8.s());

    // With Gleipnir (+75 AoE -> 975u range): live Dota 7029 locks onto Axe at 940u (phased = true);
    // dotaoss (`systems/troll_warlord.rs:581`) calls `lv_int` instead of `lv_aoe` (phased = false).
    s.hero(troll)
        .at(ARENA_WEST)
        .hold()
        .item("item_gungir")
        .refresh_hero(true, true);
    s.hero(troll).cast(Ab::BATTLE_TRANCE).until_cast();
    s.advance(200.ms());
    s.observe(troll).phased.assert_true();
}

#[test]
fn battle_trance_l20r_ally_buff_is_basic_dispellable_by_enemies() {
    let (mut s, [troll, ally, _foe]) = TestServer::arena([
        me().level(25).learn(Ab::BATTLE_TRANCE, 3).no_auto_attack(),
        Seat::rad(HeroId::LION)
            .at(arena_offset(0, 120))
            .level(10)
            .no_auto_attack(),
        Seat::dire(HeroId::SVEN).east(600).no_auto_attack(),
    ])
    .passive()
    .build();
    s.hero(troll).talent(TalentSlot::of::<5>());
    s.advance(200.ms());

    s.hero(troll).cast(Ab::BATTLE_TRANCE).until_cast();
    s.advance(200.ms());
    // Positive controls: both Troll and ally receive their buffs.
    s.observe(troll).has_effect(Ef::BATTLE_TRANCE).assert_true();
    s.observe(ally)
        .has_effect(Ef::BATTLE_TRANCE_ALLY)
        .assert_true();

    // Basic enemy dispel on both: Troll's own Battle Trance survives (control in both engines),
    // while ally's BATTLE_TRANCE_ALLY is dispelled in live Dota 7029 (false vs dotaoss true).
    s.dispel(troll, false, true);
    s.dispel(ally, false, true);
    s.advance(100.ms());
    s.observe(troll).has_effect(Ef::BATTLE_TRANCE).assert_true();
    s.observe(ally)
        .has_effect(Ef::BATTLE_TRANCE_ALLY)
        .assert_false();
}

#[test]
fn fervor_does_not_stack_on_blinded_missed_attacks() {
    // Live Dota 7029: missed attacks under Tinker Laser (100% blind) do NOT grant Fervor stacks.
    // Verified via Switch Stance innate armor (+1 armor per 30 bonus AS = +1.0 armor per Fervor stack).
    let (mut s, [troll, tinker]) = TestServer::arena([
        me().level(10).learn(Ab::FERVOR, 4).held().no_auto_attack(),
        Seat::dire(HeroId::TINKER)
            .east(300)
            .level(7)
            .learn(Ab::LASER, 4)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.advance(100.ms());
    // L10 Troll: AGI 24 + 9*3.3 = 53.7 -> armor = -1 + 53.7/6 + 53.7/30 = 9.74.
    let base_armor = || {
        Interval::data(
            "L10 Troll 0-stack baseline armor = 9.74",
            Fixed::from_ratio(970, 100)..=Fixed::from_ratio(978, 100),
        )
    };
    s.observe(troll).armor.assert_in(base_armor());

    // Blind Troll with Tinker Laser (5.5s blind) and attack Tinker for 2.5s: 0 damage, 0 Fervor stacks!
    s.hero(tinker).cast_on(Ab::LASER, troll).until_cast();
    s.advance(100.ms());
    let m = s.checkpoint();
    s.hero(troll).attack(tinker);
    s.advance(2.5.s());
    s.hero(troll).hold();
    s.observe_damage_since(m, tinker).by_attack().assert_eq(0);
    s.observe(troll).armor.assert_in(base_armor());

    // Positive control: once blind wears off, 2 landed attacks add +1 Fervor stack (+1.0 armor -> 10.74)!
    s.advance(3.5.s());
    s.hero(troll).attack(tinker).until_hit_on(tinker);
    s.hero(troll).hold();
    s.hero(troll).attack(tinker).until_hit_on(tinker);
    s.hero(troll).hold();
    s.advance(100.ms());
    s.observe(troll).armor.assert_in(Interval::data(
        "Positive control: 2nd landed hit adds 1 Fervor stack (+1.0 armor -> 10.74)",
        Fixed::from_ratio(1070, 100)..=Fixed::from_ratio(1078, 100),
    ));
}

/// Troll Warlord with Fervor and the Shard swings at a hero east of him for ten seconds: how many
/// attacks strike that hero, and how many each of two others.
fn axes_thrown_beside(others: [SeatSpec; 2]) -> [usize; 3] {
    let [first, second] = others;
    let (mut s, [troll, main, first, second]) = TestServer::arena([
        rad(HeroId::TROLL_WARLORD)
            .level(25)
            .learn(Ab::FERVOR, 4)
            .shard()
            .items(["item_moon_shard"; 3]),
        sturdy(HeroId::PUDGE).east(300),
        first,
        second,
    ])
    .build();
    let mark = s.checkpoint();
    s.hero(troll).attack(main);
    s.advance(10.s());
    [main, first, second].map(|seat| {
        let id = s.entity_of(troll, seat).expect("a seen hero");
        let log = s.events_for(troll).since(mark);
        let struck = |kind: &EventKind| matches!(*kind, EventKind::Damaged { target, inflictor: None, .. } if target == id);
        log.all().filter(|event| struck(&event.kind)).count()
    })
}

fn sturdy(hero: HeroId) -> SeatSpec {
    dire(hero).level(30).items([ItemId::HEART; 6])
}

/// A hero of the Radiant that does only what it is ordered to.
fn rad(hero: HeroId) -> SeatSpec {
    Seat::rad(hero).held().no_auto_attack()
}

/// A hero of the Dire that does only what it is ordered to.
fn dire(hero: HeroId) -> SeatSpec {
    Seat::dire(hero).held().no_auto_attack()
}

/// The additional attack goes for the closest other enemy, whoever came into the world first.
#[test]
#[ignore = "pv3 RED: the Shard of Fervor strikes the closest other enemy (dotaoss: the first that came into the world)"]
fn fervor_shard_axe_goes_for_the_closest_other_enemy() {
    let [main, far, near] = axes_thrown_beside([
        sturdy(HeroId::LINA).at(arena_offset(400, -300)),
        sturdy(HeroId::LION).at(arena_offset(200, 150)),
    ]);
    assert!(main > 20, "Troll swings: {main}");
    assert_eq!((far, near > 0), (0, true), "far {far}, near {near}");
}

/// With nobody else in reach there is no additional attack.
#[test]
#[ignore = "pv3 RED: the Shard of Fervor throws nothing at a lone target (live 0 of 61 swings; dotaoss half as many again)"]
fn fervor_shard_throws_no_second_axe_at_a_lone_target() {
    let away = |hero, dx| sturdy(hero).east(dx);
    let [alone, ..] = axes_thrown_beside([away(HeroId::LINA, 1500), away(HeroId::LION, 1600)]);
    let [beside, _, near] = axes_thrown_beside([
        away(HeroId::LINA, 1500),
        sturdy(HeroId::LION).at(arena_offset(200, 150)),
    ]);
    assert!(near > 10, "the other is struck {near} times");
    Interval::data("the swings of ten seconds", beside - 2..=beside + 2)
        .assert_contains(alone, "blows at a lone target");
}

/// How many of the procs in `outcomes` came within `span` attacks of the one before.
fn procs_soon_after_another(outcomes: &[bool], span: usize) -> usize {
    let at: Vec<usize> = (0..outcomes.len()).filter(|&i| outcomes[i]).collect();
    at.windows(2)
        .filter(|pair| pair[1] - pair[0] <= span)
        .count()
}

/// Maim grows likelier with every attack without it, so it seldom follows on the very next one: 6%
/// of the time, and not 20% as with an even roll.
#[test]
#[ignore = "pv3 RED: Maim is pseudo-random (live 6 in 100 right after another; dotaoss rolls evenly)"]
fn berserkers_rage_maim_rolls_with_the_pseudo_random_distribution() {
    let (mut s, [troll, foe]) = TestServer::arena([
        rad(HeroId::TROLL_WARLORD)
            .level(25)
            .learn(Ab::BERSERKERS_RAGE, 4)
            .items(["item_moon_shard"; 3]),
        dire(HeroId::PUDGE)
            .level(30)
            .east(300)
            .items([ItemId::HEART; 6]),
    ])
    .build();
    let rage = Inflictor::Ability(Ab::BERSERKERS_RAGE);
    let maimed: Vec<bool> = s
        .sample_hero_swings(troll, foe, 600)
        .iter()
        .map(|swing| swing.procs.iter().any(|&(by, _)| by == rage))
        .collect();
    let procs = maimed.iter().filter(|&&maim| maim).count();
    Interval::data("20% of 600", 90..=150).assert_contains(procs, "maims");
    Interval::data("6% of 120 with room for chance", 0..=procs * 12 / 100)
        .assert_contains(procs_soon_after_another(&maimed, 1), "right after another");
}

/// Ensnare is rolled as Maim is: it seldom follows on the attack right after another.
#[test]
#[ignore = "pv3 RED: Ensnare is pseudo-random (live 7 in 100 right after another; dotaoss rolls evenly)"]
fn berserkers_rage_ensnare_rolls_with_the_pseudo_random_distribution() {
    let (mut s, [troll, foe]) = TestServer::arena([
        rad(HeroId::TROLL_WARLORD)
            .level(25)
            .learn(Ab::BERSERKERS_RAGE, 1)
            .items(["item_moon_shard"; 2]),
        dire(HeroId::PUDGE)
            .level(30)
            .east(120)
            .items([ItemId::HEART; 6]),
    ])
    .build();
    s.hero(troll).cast(Ab::SWITCH_STANCE);
    s.advance(300.ms());
    let mut ensnared = Vec::new();
    for _ in 0..600 {
        s.hero(foe).refresh_hero(true, true).dispel(true, false);
        s.hero(troll).attack(foe).until_hit_on(foe);
        ensnared.push(s.view(foe).has_effect(Ef::BERSERKERS_RAGE_ENSNARE));
    }
    let procs = ensnared.iter().filter(|&&caught| caught).count();
    Interval::data("20% of 600", 90..=150).assert_contains(procs, "ensnares");
    Interval::data("6% of 120 with room for chance", 0..=procs * 12 / 100).assert_contains(
        procs_soon_after_another(&ensnared, 1),
        "right after another",
    );
}

/// Summons the Spirit Bear of `druid` and stands it at `at`.
fn spirit_bear(s: &mut TestServer, druid: SeatHandle, at: Vec2) -> UnitHandle {
    s.hero(druid).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.summoned(druid, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0);
    s.unit(bear).at(at).hold();
    bear
}

/// Battle Trance goes for the closest hero, and a Spirit Bear counts as one.
#[test]
#[ignore = "pv3 RED: Battle Trance takes a Spirit Bear for a hero (dotaoss passes it by)"]
fn battle_trance_attacks_a_spirit_bear_nearer_than_a_hero() {
    let (mut s, [troll, druid]) = TestServer::arena([
        rad(HeroId::TROLL_WARLORD)
            .level(18)
            .learn(Ab::BATTLE_TRANCE, 3),
        dire(HeroId::LONE_DRUID)
            .level(7)
            .east(800)
            .item(ItemId::HEART),
    ])
    .build();
    let bear = spirit_bear(&mut s, druid, arena_offset(0, 300));
    s.hero(druid).at(arena_east(800)).hold();
    s.advance(100.ms());
    let mark = s.checkpoint();
    s.hero(troll).cast(Ab::BATTLE_TRANCE).until_cast();
    s.advance(1.s());
    s.observe_damage_since(mark, bear).total().assert_gt(0);
}

/// An image of Troll Warlord gains Fervor by its own blows, as he does by his.
#[test]
#[ignore = "pv3 RED: an illusion of Troll gains Fervor by its blows (live 8 stacks in 5 s; dotaoss none)"]
fn fervor_gathers_on_an_illusion_that_keeps_to_one_target() {
    let blows = |fervor: u8| {
        let (mut s, [troll, foe]) = TestServer::arena([
            rad(HeroId::TROLL_WARLORD)
                .level(25)
                .learn(Ab::FERVOR, fervor)
                .item(ItemId::MANTA),
            sturdy(HeroId::PUDGE).east(300),
        ])
        .build();
        let images = s.spawn_manta_illusions(troll);
        s.advance(300.ms());
        s.hero(troll).at(arena_east(-1500)).hold();
        for &image in &images {
            s.unit(image).attack(foe);
        }
        let mark = s.checkpoint();
        s.advance(6.s());
        let log = s.events_for(foe).since(mark);
        log.damaged(foe).count()
    };
    let (without, with) = (blows(0), blows(4));
    assert!(without > 8, "the images swing: {without}");
    assert!(
        with * 10 >= without * 13,
        "{without} blows without Fervor, {with} with"
    );
}
