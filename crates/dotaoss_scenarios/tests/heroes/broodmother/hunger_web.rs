//! Insatiable Hunger (Q) and Spin Web (W) tests for Broodmother.

use dotaoss_proto::{
    AbilityId as Ab, ControlKind, DamageKind, EffectId as Ef, HeroId, ItemId, StatusFlags,
    TalentSlot, Team,
};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, arena_east};

use super::{brood_passive_vs, brood_vs, land_hits, spawn_single_spiderling};
use dotaoss_scenarios::helpers::fx;

// =============================================================================
// Insatiable Hunger (Q)
// =============================================================================

#[test]
fn broodmother_insatiable_hunger_rank_sweep_mana_cd_damage_and_duration() {
    // Ranks 1..4: mana 70, CD 45/40/35/30, bonus_damage +40/50/60/70%, duration 8/10/12/14s.
    // L10 Brood base avg damage = 80 (77..83).
    // Note: expiry check uses +1.0s past base duration here; exact 0.5s aura-linger expiry is isolated
    // in `broodmother_insatiable_hunger_aura_linger_extends_buff_duration`.
    let (mut s, [b, _]) = brood_passive_vs(HeroId::AXE, 600, 10, &[]);
    s.observe(b).attack_damage.assert_eq(80);

    let ranks: [(u64, i32, u64); 4] = [(45, 112, 8), (40, 120, 10), (35, 128, 12), (30, 136, 14)];
    for (idx, (cd_s, expected_dmg, dur_s)) in ranks.into_iter().enumerate() {
        s.hero(b)
            .learn(Ab::INSATIABLE_HUNGER, 1)
            .refresh_hero(true, true);
        s.set_mana(b, 200);
        s.hero(b).cast(Ab::INSATIABLE_HUNGER).until_cast();
        s.observe(b).has_effect(Ef::INSATIABLE_HUNGER).assert_true();
        s.observe(b).mana.assert_in(Interval::data(
            "200 - 70 mana + ~0.2s cast-point regen",
            130..=132,
        ));
        s.observe(b)
            .ability(Ab::INSATIABLE_HUNGER)
            .cooldown
            .assert_in(Interval::data(
                "cooldown right after cast",
                (cd_s * 1000 - 100).ms()..=cd_s.s(),
            ));
        s.observe(b).attack_damage.assert_in(Interval::data(
            "base avg 80 * (1 + pct), floor/round",
            (expected_dmg - 1)..=expected_dmg,
        ));

        if idx == 0 || idx == 3 {
            s.advance((dur_s * 1000 - 300).ms());
            s.observe(b).has_effect(Ef::INSATIABLE_HUNGER).assert_true();
            s.advance(1.2.s());
            s.observe(b)
                .has_effect(Ef::INSATIABLE_HUNGER)
                .assert_false();
            s.observe(b).attack_damage.assert_eq(80);
        }
    }
}

/// R1 Insatiable Hunger (8s) holds its modifier and its damage for the half second its aura
/// lingers. Its +40% makes 112 of the 80 base damage of a level 10 Broodmother.
///
/// Live Dota 7.42a (build 7029) is WRONG on that last point: it reads 111, losing a point to
/// float32 where the product is a whole number. At every other level and rank it agrees.
#[test]
fn broodmother_insatiable_hunger_aura_linger_extends_r1_duration() {
    let (mut s, [b, _]) = brood_passive_vs(HeroId::AXE, 600, 10, &[(Ab::INSATIABLE_HUNGER, 1)]);
    s.hero(b).cast(Ab::INSATIABLE_HUNGER).until_cast();
    s.observe(b).has_effect(Ef::INSATIABLE_HUNGER).assert_true();
    s.observe(b).attack_damage.assert_eq(112);
    // Control: active with its bonus at 7.7s.
    s.advance(7.7.s());
    s.observe(b).has_effect(Ef::INSATIABLE_HUNGER).assert_true();
    s.observe(b).attack_damage.assert_eq(112);
    // Still active and still +40% at 8.3s.
    s.advance(600.ms()); // 8.3s
    s.observe(b).attack_damage.assert_eq(112);
    s.observe(b).has_effect(Ef::INSATIABLE_HUNGER).assert_true();
    // Control: gone by 8.9s.
    s.advance(600.ms()); // 8.9s
    s.observe(b)
        .has_effect(Ef::INSATIABLE_HUNGER)
        .assert_false();
    s.observe(b).attack_damage.assert_eq(80);
}

#[test]
fn broodmother_insatiable_hunger_scales_base_damage_not_bonus_green_damage() {
    // Sacred Relic gives +55 bonus (green) damage in 7.42a.
    // L10 Brood base avg = 80 (77..83). With Relic = 135.
    // R4 Insatiable Hunger (+70%): adds +56 (70% of 80 base) -> 190..191 (NOT +94.5 = 70% of 135!).
    let (mut s, [b, _]) = brood_passive_vs(HeroId::AXE, 600, 10, &[(Ab::INSATIABLE_HUNGER, 4)]);
    s.hero(b).item("item_relic");
    s.advance(100.ms());
    s.observe(b).attack_damage.assert_eq(135);

    s.hero(b).cast(Ab::INSATIABLE_HUNGER).until_cast();
    s.observe(b)
        .attack_damage
        .assert_in(Interval::data("135 + 70% of 80 base (55..56)", 190..=191));
}

#[test]
fn broodmother_insatiable_hunger_lifesteal_hero_creep_and_l10_talent() {
    // Ranged Lion (0 melee block, 18 AGI = 3 armor -> 0.8475x phys).
    // L15 Brood base 94..100 -> R4 Hunger (+70%) = 159..170 -> 134.7..144.1 dmg on Lion!
    let (mut s, [b, foe]) = brood_vs(HeroId::LION, 130, 15, &[(Ab::INSATIABLE_HUNGER, 4)]);
    s.hero(foe).item(ItemId::HEART).item(ItemId::HEART);
    s.hero(b).cast(Ab::INSATIABLE_HUNGER).until_cast();

    // Base R4 (100% hero lifesteal): ~140 dmg -> ~140 heal (+ regen).
    s.set_hp(b, 400);
    let hp0 = s.observe(b).hp;
    let m1 = s.checkpoint();
    land_hits(&mut s, b, foe, 1);
    s.observe_damage_since(m1, foe)
        .by_attack()
        .assert_in(Interval::data(
            "R4 Hunger 1 hit on L1 Lion (159..170 * 0.8475)",
            134..=145,
        ));
    (s.observe(b).hp - hp0).assert_in(Interval::data(
        "100% hero lifesteal on ~140 hit + ~0.4s regen (~2)",
        135..=149,
    ));

    // L10L (`special_bonus_unique_broodmother_6`, TalentSlot::of::<0>()): +20% -> 120% lifesteal (~168 + ~2 regen)!
    s.hero(b)
        .talent(TalentSlot::of::<0>())
        .refresh_hero(true, true)
        .cast(Ab::INSATIABLE_HUNGER)
        .until_cast();
    s.set_hp(b, 400);
    let hp1 = s.observe(b).hp;
    land_hits(&mut s, b, foe, 1);
    (s.observe(b).hp - hp1).assert_in(Interval::data(
        "120% hero lifesteal on ~140 hit (~168) + ~0.4s regen (~2)",
        161..=178,
    ));

    // Creep lifesteal (40% creep penalty -> 72% of damage dealt vs melee creep with 2 armor = ~147 dmg * 0.72 = ~106 HP).
    let creep = s.spawn_demo_melee_creep(b, Team::Dire, arena_east(-130));
    s.unit(creep).hold();
    s.set_hp(b, 400);
    let hp2 = s.observe(b).hp;
    s.hero(b).attack(creep).until_hit_on(creep);
    s.hero(b).stop();
    (s.observe(b).hp - hp2).assert_in(Interval::data(
        "120% lifesteal * 0.6 creep factor on ~147 hit (~106) + regen (~2)",
        100..=118,
    ));
}

#[test]
fn broodmother_insatiable_hunger_shard_ramp_timeline_and_refresher_reset() {
    // Shard: +4% base damage every 1.0s while Insatiable Hunger is active.
    // L10 Brood base avg = 80 (77..83):
    // t=0.2s: +70% -> 135..136, t=1.2s: +74% -> 138..139, t=2.2s: +78% -> 141..142, t=4.2s: +86% -> 148..149.
    let (mut s, [b, _]) = brood_passive_vs(HeroId::AXE, 600, 10, &[(Ab::INSATIABLE_HUNGER, 4)]);
    s.hero(b).shard().item("item_refresher");
    s.hero(b).cast(Ab::INSATIABLE_HUNGER).until_cast();

    s.advance(200.ms());
    s.observe(b)
        .attack_damage
        .assert_in(Interval::data("+70% initial", 135..=136));

    s.advance(1.s()); // t=1.2s
    s.observe(b)
        .attack_damage
        .assert_in(Interval::data("+74% after 1s", 138..=139));

    s.advance(1.s()); // t=2.2s
    s.observe(b)
        .attack_damage
        .assert_in(Interval::data("+78% after 2s", 141..=142));

    s.advance(2.s()); // t=4.2s
    s.observe(b)
        .attack_damage
        .assert_in(Interval::data("+86% after 4s", 148..=149));

    // Refresher recast resets the Shard ramp back to initial +70%.
    s.hero(b).use_item("item_refresher").until_cast();
    s.hero(b).cast(Ab::INSATIABLE_HUNGER).until_cast();
    s.advance(200.ms());
    s.observe(b)
        .attack_damage
        .assert_in(Interval::data("reset to +70% after Refresher", 135..=136));
}

#[test]
fn broodmother_insatiable_hunger_spiderling_aura_radius_and_lifesteal() {
    // Insatiable Hunger shares aura (1200u) with Spiderlings.
    // Spawn creep 2 on the opposite side (-200) so sp_in doesn't steal the kill!
    let (mut s, [b, foe]) = brood_vs(
        HeroId::LION,
        1500,
        25,
        &[(Ab::SPAWN_SPIDERLINGS, 3), (Ab::INSATIABLE_HUNGER, 4)],
    );
    s.hero(b).talent(TalentSlot::of::<7>()); // L25R -0.15s BAT
    s.hero(foe).item(ItemId::HEART).item(ItemId::HEART);

    let sp_in = spawn_single_spiderling(&mut s, b, arena_east(180), 3, 0);
    s.unit(sp_in).at(arena_east(400)).hold();
    let sp_out = spawn_single_spiderling(&mut s, b, arena_east(-200), 3, 1);
    s.unit(sp_out).at(arena_east(1400)).hold();
    // Wait for Spider's Milk heal from spawning sp_out to finish so sp_in HP delta is pure lifesteal!
    s.wait_for_unit_effect_end(sp_in, Ef::SPIDERS_MILK_HEAL, 4.s());
    s.advance(200.ms());

    s.hero(b).cast(Ab::INSATIABLE_HUNGER).until_cast();
    s.advance(200.ms());

    s.observe(sp_in)
        .has_effect(Ef::INSATIABLE_HUNGER)
        .assert_true();
    s.observe(sp_out)
        .has_effect(Ef::INSATIABLE_HUNGER)
        .assert_false();

    // Verify Spiderling attack damage (30..31 -> no bonus damage_pct shared, lifesteal/BAT only)
    // and Spiderling lifesteals from Insatiable Hunger aura on attack vs ranged Lion.
    s.observe(sp_in)
        .attack_damage
        .assert_in(Interval::data("R3 Spiderling damage under Hunger", 30..=31));
    s.hero(foe).at(arena_east(480)).hold();
    s.set_hp(sp_in, 100);
    let sp_hp0 = s.observe(sp_in).hp;
    s.unit(sp_in).attack(foe).until_hit_on(foe);
    s.unit(sp_in).stop();
    // R3 Spiderling avg dmg = 30.5 -> ~26.5 after Lion armor -> 100% lifesteal heals ~26 HP (+1 regen).
    (s.observe(sp_in).hp - sp_hp0).assert_in(Interval::data(
        "Spiderling 100% lifesteal from Hunger aura",
        24..=32,
    ));
}

#[test]
fn broodmother_insatiable_hunger_undispellable_silence_root_and_bkb() {
    let (mut s, [b, foe]) = brood_passive_vs(HeroId::AXE, 400, 10, &[(Ab::INSATIABLE_HUNGER, 4)]);
    s.hero(b)
        .item("item_black_king_bar")
        .item(ItemId::LOTUS_ORB);
    s.hero(foe).item("item_nullifier");

    // Silence blocks casting Insatiable Hunger.
    s.hero(b).control(b, ControlKind::Silence, 2.s());
    s.hero(b).try_cast(Ab::INSATIABLE_HUNGER).allow_rejected();
    s.advance(400.ms());
    s.observe(b)
        .has_effect(Ef::INSATIABLE_HUNGER)
        .assert_false();
    s.wait_status_end(b, StatusFlags::SILENCED);

    // Root does NOT block Insatiable Hunger.
    s.hero(b).root_self(2.s());
    s.hero(b).cast(Ab::INSATIABLE_HUNGER).until_cast();
    s.observe(b).has_effect(Ef::INSATIABLE_HUNGER).assert_true();

    // Nullifier (continuous basic dispel) and BKB do NOT remove Insatiable Hunger.
    s.hero(foe).use_item_on("item_nullifier", b).until_hit();
    s.advance(400.ms());
    s.observe(b).has_effect(Ef::INSATIABLE_HUNGER).assert_true();

    s.hero(b).use_item("item_black_king_bar").until_cast();
    s.observe(b).has_effect(Ef::INSATIABLE_HUNGER).assert_true();
}

#[test]
fn broodmother_insatiable_hunger_persists_through_death() {
    let (mut s, [b, _]) = brood_passive_vs(HeroId::AXE, 400, 10, &[(Ab::INSATIABLE_HUNGER, 4)]);
    s.hero(b).item("item_black_king_bar");

    s.hero(b).cast(Ab::INSATIABLE_HUNGER).until_cast();
    s.hero(b).use_item("item_black_king_bar").until_cast();
    s.observe(b).has_effect(Ef::INSATIABLE_HUNGER).assert_true();
    s.observe(b).debuff_immune.assert_true();

    s.hero(b).suicide();
    s.wait_death(b);
    s.hero(b).respawn();

    // In-test control passing in both engines: BKB debuff immunity ends on death.
    s.observe(b).debuff_immune.assert_false();
    // Insatiable Hunger persists through death (live Dota 7029).
    s.observe(b).has_effect(Ef::INSATIABLE_HUNGER).assert_true();
}

// =============================================================================
// Spin Web (W)
// =============================================================================

#[test]
fn broodmother_spin_web_ranks_charges_ms_phased_and_zero_regen() {
    let (mut s, [b, _]) = brood_passive_vs(HeroId::AXE, 1500, 10, &[]);

    let ranks: [(u8, i32, i32); 4] = [
        (3, 627, 2), // R1: 313.5
        (5, 342, 1), // R2: 342
        (7, 741, 2), // R3: 370.5
        (9, 399, 1), // R4: 399
    ];
    for (idx, (expected_charges, ms_num, ms_den)) in ranks.into_iter().enumerate() {
        s.hero(b).learn(Ab::SPIN_WEB, 1);
        if idx == 0 {
            s.observe(b)
                .ability(Ab::SPIN_WEB)
                .charges
                .assert_eq(expected_charges);
            s.set_mana(b, 200);
            s.hero(b).cast_on(Ab::SPIN_WEB, ARENA_WEST).until_cast();
            s.observe(b).mana.assert_in(Interval::data(
                "200 - 40 mana + ~0.4s cast-point regen",
                160..=163,
            ));
            s.observe(b)
                .ability(Ab::SPIN_WEB)
                .charges
                .assert_eq(expected_charges - 1);
        } else {
            s.observe(b)
                .ability(Ab::SPIN_WEB)
                .charges
                .assert_eq(expected_charges - 1);
        }
        s.advance(150.ms());
        s.observe(b).has_effect(Ef::SPIN_WEB).assert_true();
        s.observe(b).phased.assert_true();
        s.observe(b)
            .move_speed
            .assert_ratio(ms_num, ms_den, "Spin Web bonus move speed");
    }

    // Verify health_regen = 0 on web: L10 Brood natural regen = 4.65/s (~9 HP in 2s).
    s.set_hp(b, 200);
    let hp0 = s.observe(b).hp;
    s.advance(2.s());
    (s.observe(b).hp - hp0).assert_in(Interval::data(
        "L10 natural regen only (4.65/s * 2s)",
        8..=11,
    ));
}

#[test]
fn broodmother_spin_web_eviction_on_max_count_and_leave_cleanup() {
    // R1 max count = 3. Placing 4th web evicts 1st web.
    let (mut s, [b, _]) = brood_passive_vs(HeroId::AXE, 2500, 10, &[(Ab::SPIN_WEB, 1)]);
    s.hero(b).item("item_refresher");

    // Place 3 webs at ARENA_WEST, east(1400), east(2600).
    s.hero(b).cast_on(Ab::SPIN_WEB, ARENA_WEST).until_cast();
    s.advance(150.ms());
    s.observe(b).has_effect(Ef::SPIN_WEB).assert_true();
    s.observe(b).phased.assert_true();

    for dx in [1400, 2600] {
        s.hero(b).cast_on(Ab::SPIN_WEB, arena_east(dx)).until_cast();
    }
    s.advance(200.ms());
    s.observe(b).has_effect(Ef::SPIN_WEB).assert_true();

    // 4th web evicts 1st web at ARENA_WEST; Brood at ARENA_WEST (>1200u from east(1400)) loses SPIN_WEB!
    s.hero(b).use_item("item_refresher").until_cast();
    s.hero(b)
        .cast_on(Ab::SPIN_WEB, arena_east(3800))
        .until_cast();
    s.advance(700.ms());
    s.observe(b).has_effect(Ef::SPIN_WEB).assert_false();
    s.observe(b).phased.assert_false();
    s.observe(b).move_speed.assert_eq(fx(285));
}

#[test]
fn broodmother_spin_web_global_overlap_cast_range_and_gleipnir_radius() {
    // Cast range is 1200 on bare ground, OR global when overlapping an existing web (dist <= 2*radius).
    // Radius is 1200 (1260 with Gleipnir `item_gungir` +60 AoE).
    let (mut s, [b, _]) = brood_passive_vs(HeroId::AXE, 2500, 10, &[(Ab::SPIN_WEB, 2)]);
    s.hero(b).cast_on(Ab::SPIN_WEB, ARENA_WEST).until_cast();

    // Move Brood 3000u away from Web 1, then cast Web 2 overlapping Web 1 at east(1000) -> global cast succeeds!
    s.hero(b).at(arena_east(-3000)).hold();
    s.hero(b)
        .cast_on(Ab::SPIN_WEB, arena_east(1000))
        .until_cast();
    s.observe(b).ability(Ab::SPIN_WEB).charges.assert_eq(3);

    // Inside Web 2 (east(1000)): SPIN_WEB active.
    s.hero(b).at(arena_east(1000)).hold();
    s.advance(150.ms());
    s.observe(b).has_effect(Ef::SPIN_WEB).assert_true();

    // At east(2235) (1235u from east(1000) -> outside 1200u): SPIN_WEB inactive.
    s.hero(b).at(arena_east(2235)).hold();
    s.advance(700.ms());
    s.observe(b).has_effect(Ef::SPIN_WEB).assert_false();

    // Equip Gleipnir (+60 AoE -> 1260 radius) and cast a fresh web at east(1000): east(2235) is now INSIDE!
    s.hero(b).item("item_gungir");
    s.hero(b).at(arena_east(1000)).hold();
    s.hero(b)
        .cast_on(Ab::SPIN_WEB, arena_east(1000))
        .until_cast();
    s.hero(b).at(arena_east(2235)).hold();
    s.advance(200.ms());
    s.observe(b).has_effect(Ef::SPIN_WEB).assert_true();
}

#[test]
fn broodmother_spin_web_l20_charge_restore_l25_break_cap_and_damage_immunity() {
    let (mut s, [b, foe]) = brood_passive_vs(HeroId::AXE, 400, 25, &[(Ab::SPIN_WEB, 4)]);
    s.hero(b)
        .item("item_travel_boots_2")
        .item("item_sange_and_yasha")
        .item("item_wind_lace")
        .talent(TalentSlot::of::<5>()); // L20R -6s restore taken BEFORE spending first charge!

    s.hero(b).cast_on(Ab::SPIN_WEB, ARENA_WEST).until_cast();
    s.advance(150.ms());
    s.observe(b).has_effect(Ef::SPIN_WEB).assert_true();
    s.observe(b).move_speed.assert_eq(fx(550));
    s.observe(b).ability(Ab::SPIN_WEB).charges.assert_eq(8);

    // Low HP / taking hero damage does NOT slow Spin Web MS in 7.42a.
    s.set_hp(b, 100);
    s.hero(foe).damage_on(b, 20, DamageKind::Pure);
    s.advance(150.ms());
    s.observe(b).move_speed.assert_eq(fx(550));

    // Verify L20R charge restore time = 21s (still 8 at 20.4s, restored to 9 by 21.4s).
    s.advance(20.1.s());
    s.observe(b).ability(Ab::SPIN_WEB).charges.assert_eq(8);
    s.advance(1.2.s());
    s.observe(b).ability(Ab::SPIN_WEB).charges.assert_eq(9);

    // Take L25L, leave and re-enter web -> breaks 550 cap to 643.7!
    s.hero(b).talent(TalentSlot::of::<6>());
    s.hero(b).at(arena_east(1500)).hold();
    s.advance(700.ms());
    s.hero(b).at(ARENA_WEST).hold();
    s.advance(200.ms());
    s.observe(b)
        .move_speed
        .assert_ratio(6437, 10, "410 * 1.57 uncapped on Spin Web with L25L");
}

#[test]
fn broodmother_spin_web_applies_to_spiderlings_and_recharges_while_dead() {
    let (mut s, [b, _]) = brood_passive_vs(
        HeroId::AXE,
        1500,
        25,
        &[(Ab::SPIN_WEB, 4), (Ab::SPAWN_SPIDERLINGS, 1)],
    );
    s.hero(b).talent(TalentSlot::of::<5>()); // 21s restore
    let sp = spawn_single_spiderling(&mut s, b, arena_east(200), 1, 0);
    s.observe(sp).move_speed.assert_eq(fx(350));

    s.hero(b).cast_on(Ab::SPIN_WEB, ARENA_WEST).until_cast();
    s.advance(150.ms());
    s.observe(sp).has_effect(Ef::SPIN_WEB).assert_true();
    s.observe(sp).phased.assert_true();
    s.observe(sp).move_speed.assert_eq(fx(490));

    // Spin Web charges continue restoring while Broodmother is dead.
    s.observe(b).ability(Ab::SPIN_WEB).charges.assert_eq(8);
    s.hero(b).suicide();
    s.wait_death(b);
    s.advance(22.s());
    s.hero(b).respawn();
    s.observe(b).ability(Ab::SPIN_WEB).charges.assert_eq(9);
}

/// Live Dota 7.42a (`build 7029`): leaving a Spin Web lingers `modifier_broodmother_spin_web` for
/// 0.20s (`modifier_broodmother_spin_web_invisible_applier` dur=0.20): Broodmother still keeps
/// her web haste (399 MS) 0.10s after leaving and drops to bare 285 MS by 0.30s.
#[test]
#[ignore = "pv3 RED: Spin Web buff drops at 2 ticks (67ms) instead of lingering 0.20s after leaving: live 7029 MS at +100ms is 399 (on-web 399, +300ms 285), dotaoss 285"]
fn broodmother_spin_web_lingers_for_two_tenths_of_a_second_after_leaving() {
    let (mut s, [b, _]) = brood_passive_vs(HeroId::AXE, 1800, 7, &[(Ab::SPIN_WEB, 4)]);
    // Control: bare MS outside web = 285, inside R4 web (+40% MS) = 399.
    s.observe(b).move_speed.assert_eq(fx(285));
    s.hero(b).cast_on(Ab::SPIN_WEB, ARENA_WEST).until_cast();
    s.advance(200.ms());
    s.observe(b).move_speed.assert_eq(fx(399));

    // Step far outside the web: at +0.10s the 0.20s linger still holds (399 MS), gone by +0.35s (285 MS).
    s.hero(b).at(arena_east(-1500)).hold();
    s.advance(100.ms());
    s.observe(b).move_speed.assert_eq(fx(399));
    s.advance(250.ms());
    s.observe(b).move_speed.assert_eq(fx(285));
}
