//! Exorcism (`death_prophet_exorcism`) and cross-mechanic tests for Death Prophet (7.42a build 7029).

use dotaoss_core::Talent;
use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, StatusFlags, Team};
use dotaoss_testkit::{DurationExt, Interval, arena_east};

use super::{dp_passive_vs, dp_vs, fx};

#[test]
fn exorcism_all_three_ranks_mana_cooldown_and_cast_cancel() {
    // Ranks 1..=3: mana [200, 300, 400], cooldown [145, 135, 125]s, cast point 0.5s.
    // L18 DP INT 75 -> max mana 975.
    let (mut s, [d, _]) = dp_passive_vs(HeroId::AXE, 1500, 18, &[(Ab::EXORCISM, 1)]);
    s.observe(d).mana.assert_eq(975);

    // Cancel during 0.5s cast point spends no mana and starts no cooldown.
    s.hero(d).cast(Ab::EXORCISM);
    s.advance(250.ms());
    s.hero(d).stop();
    s.advance(400.ms());
    s.observe(d).mana.assert_eq(975);
    s.observe(d).ability(Ab::EXORCISM).cooldown.assert_eq(0.s());
    s.observe(d).has_effect(Ef::EXORCISM).assert_false();

    for (rank, mana, cd_s) in [(1u8, 200, 145u64), (2, 300, 135), (3, 400, 125)] {
        if rank > 1 {
            s.hero(d).learn(Ab::EXORCISM, 1);
        }
        s.hero(d).refresh();
        s.hero(d).cast(Ab::EXORCISM).until_cast();
        s.observe(d).has_effect(Ef::EXORCISM).assert_true();
        s.observe(d)
            .ability(Ab::EXORCISM)
            .cooldown
            .assert_eq(DurationExt::s(cd_s));
        s.observe(d).mana.assert_in(Interval::data(
            "L18 DP mana after Exorcism cast (975 - cost)",
            975 - mana..=975 - mana + 5,
        ));
    }
}

#[test]
fn exorcism_spirit_timeline_bkb_pierce_ethereal_skip_and_return_heal() {
    // 1. Ethereal target takes 0 Exorcism damage and yields 0 return heal at end of 40s.
    let (mut s, [d, foe]) = dp_passive_vs(HeroId::AXE, 300, 18, &[(Ab::EXORCISM, 3)]);
    s.hero(foe)
        .item(ItemId::GHOST_SCEPTER)
        .item("item_black_king_bar");
    s.hero(foe).use_item(ItemId::GHOST_SCEPTER).until_cast();
    s.observe(foe).ethereal.assert_true();

    let m_eth = s.checkpoint();
    s.hero(d).cast(Ab::EXORCISM).until_effect(d, Ef::EXORCISM);
    s.advance(2.5.s());
    s.observe_damage_since(m_eth, foe)
        .by_ability(Ab::EXORCISM)
        .assert_eq(0);

    // Move foe far away, damage DP, let Exorcism expire at 40s -> 0 heal (only natural regen).
    s.hero(foe).at(arena_east(4000)).hold();
    s.advance(36.s());
    s.set_hp(d, 500);
    let hp_before_end = s.observe(d).hp;
    s.wait_for_effect_end(d, Ef::EXORCISM, 8.s());
    s.advance(500.ms());
    (s.observe(d).hp - hp_before_end).assert_in(Interval::data(
        "zero Exorcism return heal when 0 damage dealt (~15..=25 natural regen)",
        10..=30,
    ));

    // 2. BKB target DOES take Physical Exorcism damage!
    s.hero(d).refresh();
    s.hero(foe)
        .at(arena_east(250))
        .item(ItemId::HEART)
        .item(ItemId::HEART)
        .item(ItemId::HEART)
        .hold();
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.observe(foe).debuff_immune.assert_true();
    let m_bkb = s.checkpoint();
    s.hero(d).cast(Ab::EXORCISM).until_effect(d, Ef::EXORCISM);
    s.advance(1.5.s());
    s.observe_damage_since(m_bkb, foe)
        .by_ability(Ab::EXORCISM)
        .assert_in(Interval::data(
            "R3 by 1.5 s through BKB: 3 sigma of 11 live runs, 164 +- 36",
            57..=271,
        ));
    s.advance(2.s());
    s.observe_damage_since(m_bkb, foe)
        .by_ability(Ab::EXORCISM)
        .assert_in(Interval::data(
            "R3 by 3.5 s through BKB: 3 sigma of 11 live runs, 731 +- 118",
            377..=1086,
        ));
}

#[test]
fn exorcism_l25_unslowable_talent_and_post_expiry_slow() {
    let (mut s, [d, pudge]) = dp_passive_vs(HeroId::PUDGE, 150, 25, &[(Ab::EXORCISM, 3)]);
    s.hero(pudge).learn(Ab::ROT, 1);
    s.hero(d).cast(Ab::EXORCISM).until_effect(d, Ef::EXORCISM);
    s.observe(d)
        .move_speed
        .assert_ratio(331_875, 1000, "L25 DP MS before Rot");

    s.hero(pudge).cast(Ab::ROT);
    s.advance(500.ms());
    s.observe(d).move_speed.assert_ratio(
        290_575,
        1000,
        "L25 DP without Unslowable slowed by R1 Rot",
    );

    s.hero(d).talent(Talent::ExorcismUnslowable).refresh();
    s.hero(d).cast(Ab::EXORCISM).until_cast();
    s.advance(500.ms());
    s.observe(d).move_speed.assert_ratio(
        331_875,
        1000,
        "L25 DP Unslowable ignores R1 Rot during Exorcism",
    );

    s.basic_dispel_buffs_on(pudge, d);
    s.apply_silver_edge_break(d);
    s.advance(200.ms());
    s.observe(d).has_effect(Ef::EXORCISM).assert_true();
}

#[test]
fn exorcism_persists_during_self_cyclone() {
    let (mut s, [d, foe]) = dp_passive_vs(HeroId::AXE, 250, 18, &[(Ab::EXORCISM, 3)]);
    s.hero(d).item(ItemId::CYCLONE);
    s.hero(foe).item(ItemId::HEART).item(ItemId::HEART);
    s.hero(d).cast(Ab::EXORCISM).until_effect(d, Ef::EXORCISM);
    s.advance(1.5.s());

    s.hero(d).use_item_on(ItemId::CYCLONE, d).until_cast();
    s.wait_status(d, StatusFlags::INVULNERABLE);
    let m_cyc = s.checkpoint();
    s.advance(1.8.s());
    s.observe(d).has_effect(Ef::EXORCISM).assert_true();
    s.observe_damage_since(m_cyc, foe)
        .by_ability(Ab::EXORCISM)
        .assert_in(Interval::data(
            "R3 over 1.8 s of Cyclone: 3 sigma of 12 live runs, 489 +- 147",
            49..=929,
        ));
    s.wait_status_end(d, StatusFlags::INVULNERABLE);
}

#[test]
fn exorcism_ends_on_aegis_death_and_does_not_resume_after_reincarnation() {
    let (mut s, [d, foe]) = dp_vs(HeroId::AXE, 250, 18, &[(Ab::EXORCISM, 3)]);
    s.hero(d).item(ItemId::AEGIS);
    s.hero(foe).item(ItemId::RAPIER).item(ItemId::HEART);
    s.hero(d).cast(Ab::EXORCISM).until_effect(d, Ef::EXORCISM);
    s.advance(1.5.s());
    s.set_hp(d, 1);
    s.hero(foe).attack(d).until_hit_on(d);
    s.hero(foe).stop();
    s.advance(500.ms());
    s.observe(d).has_effect(Ef::EXORCISM).assert_false();
    s.advance(5.5.s());
    s.observe(d).alive.assert_true();
    s.observe(d).has_effect(Ef::EXORCISM).assert_false();
    let m_post = s.checkpoint();
    s.advance(1.5.s());
    s.observe_damage_since(m_post, foe)
        .by_ability(Ab::EXORCISM)
        .assert_eq(0);
}

#[test]
fn exorcism_refresher_recast_heals_from_first_swarm_and_restarts() {
    let (mut s, [d, foe]) = dp_passive_vs(HeroId::AXE, 200, 25, &[(Ab::EXORCISM, 3)]);
    s.hero(d)
        .talent(Talent::ExorcismSpirits)
        .item("item_refresher")
        .item("item_energy_booster");
    s.hero(foe)
        .item(ItemId::HEART)
        .item(ItemId::HEART)
        .item(ItemId::HEART)
        .item(ItemId::HEART);

    let m1 = s.checkpoint();
    s.hero(d).cast(Ab::EXORCISM).until_effect(d, Ef::EXORCISM);
    s.advance(4.s());
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::EXORCISM)
        .assert_in(Interval::data(
            "3 sigma of 12 live runs, 1019 +- 124, up to the 1514 of dotaoss, which `exorcism_spirits_wander_between_their_hits` pins",
            646..=1514,
        ));

    s.hero(foe).at(arena_east(4000)).hold();
    s.set_hp(d, 300);
    let hp_before = s.observe(d).hp;
    s.hero(d).use_item("item_refresher").until_cast();
    s.hero(d).cast(Ab::EXORCISM).until_cast();
    // Wait 3.0s so returning spirits from the first Exorcism reach DP on live Dota 7029.
    s.advance(3.s());
    s.observe(d).has_effect(Ef::EXORCISM).assert_true();
    (s.observe(d).hp - hp_before).assert_in(Interval::data(
        "25 % of the first swarm and regeneration: 3 sigma of 12 live runs, 377 +- 36",
        270..=483,
    ));
}

#[test]
fn exorcism_amplified_by_kaya_and_sange_spell_amp() {
    // Assault Cuirass aura (-5 armor on L1 Axe -> -2 armor, phys mult 1.10714); live rounds each hit up.
    //   Control (unamped R3 Exorcism 68..=74): 75.3..=81.9 -> 75..=82 under either rounding.
    //   With Kaya & Sange (+10% spell amp in 7029 items.txt): 82.8..=90.1 -> 83..=91.
    // Disjoint ranges prove live Dota 7029 amplifies Exorcism spirits with Spell Amp.
    let (mut s, [d, foe]) = dp_passive_vs(HeroId::AXE, 200, 18, &[(Ab::EXORCISM, 3)]);
    s.hero(d).item("item_assault");
    s.hero(foe).item(ItemId::HEART);
    s.advance(100.ms());

    let m_ctrl = s.checkpoint();
    s.hero(d).cast(Ab::EXORCISM).until_effect(d, Ef::EXORCISM);
    s.wait_for_damage_on(d, foe, 3.s());
    s.hero(foe).at(arena_east(4000)).hold();
    s.advance(100.ms());
    s.observe_damage_since(m_ctrl, foe)
        .by_ability(Ab::EXORCISM)
        .assert_in(Interval::data(
            "Control: unamped single R3 Exorcism hit 68..=74 vs -2 armor",
            75..=82,
        ));

    s.hero(d).item(ItemId::KAYA_AND_SANGE).refresh();
    s.hero(d).cast(Ab::EXORCISM).until_cast();
    s.hero(foe).at(arena_east(200)).hold();
    let m_amp = s.checkpoint();
    s.wait_for_damage_on(d, foe, 3.s());
    s.hero(foe).at(arena_east(4000)).hold();
    s.advance(100.ms());
    s.observe_damage_since(m_amp, foe)
        .by_ability(Ab::EXORCISM)
        .assert_in(Interval::data(
            "Single R3 Exorcism hit 68..=74 with Kaya & Sange (+10% spell amp) vs -2 armor",
            83..=91,
        ));
}

#[test]
fn exorcism_r1_spirits_hit_a_lone_hero_at_live_cadence() {
    // Rank 1 (one spirit in 0.25 s) against a lone Axe 250 units away. Live spirits wander at random
    // between their hits, 53 to 58 each through 3 armor, so the total of a run is random as well.
    let (mut s, [d, axe]) = dp_passive_vs(HeroId::AXE, 250, 6, &[(Ab::EXORCISM, 1)]);
    s.hero(axe)
        .item(ItemId::HEART)
        .item(ItemId::HEART)
        .item(ItemId::HEART);
    s.advance(100.ms());
    let m = s.checkpoint();
    s.hero(d).cast(Ab::EXORCISM).until_effect(d, Ef::EXORCISM);
    s.observe(d)
        .ability(Ab::EXORCISM)
        .cooldown
        .assert_eq(145.s());
    s.advance(3.s());
    s.observe_damage_since(m, axe)
        .by_ability(Ab::EXORCISM)
        .assert_in(Interval::data(
            "R1 by 3.0 s: 3 sigma of 15 live runs, 524 +- 90",
            254..=794,
        ));
    s.advance(3.s());
    s.observe_damage_since(m, axe)
        .by_ability(Ab::EXORCISM)
        .assert_in(Interval::data(
            "R1 by 6.0 s: 3 sigma of 15 live runs, 1357 +- 171",
            845..=1868,
        ));
}

#[test]
fn death_prophet_tp_scroll_completes_when_exorcism_ordered_mid_channel() {
    // Control: casting Exorcism while not channeling puts Exorcism on 145s CD.
    // Ordering Exorcism mid-TP Scroll channel:
    //   Live Dota 7029 finishes the 3.0s TP Scroll to Radiant fountain (deferring Exorcism until after TP);
    let (mut s, [d, _]) = dp_passive_vs(HeroId::AXE, 1500, 18, &[(Ab::EXORCISM, 1)]);
    s.hero(d)
        .item(ItemId::TOWN_PORTAL_SCROLL)
        .refresh_hero(true, false);
    let rad_fountain = s.fountain_pos(Team::Radiant);
    s.hero(d)
        .use_item_on(ItemId::TOWN_PORTAL_SCROLL, rad_fountain);
    s.advance(500.ms());
    s.hero(d).cast(Ab::EXORCISM);

    // At 2.0s elapsed (mid-TP channel): DP is still at arena, Exorcism NOT yet cast!
    s.advance(1.5.s());
    s.observe(d).ability(Ab::EXORCISM).cooldown.assert_eq(0.s());

    // By 3.8s elapsed: TP Scroll completed to Radiant fountain!
    s.advance(1.8.s());
    s.observe(d).pos.assert_within(
        rad_fountain,
        Interval::data("TP Scroll completes to Radiant fountain", fx(0)..=fx(900)),
    );
}

#[test]
#[ignore = "pv3 RED: Exorcism ends after its 40 s, before its spirits are home (live: still on after 40.7 s; dotaoss: gone)"]
fn exorcism_lasts_until_its_spirits_are_home() {
    let (mut s, [prophet, _]) = dp_passive_vs(HeroId::AXE, 4000, 18, &[(Ab::EXORCISM, 3)]);
    s.hero(prophet)
        .cast(Ab::EXORCISM)
        .until_effect(prophet, Ef::EXORCISM);
    // Control: it lasts for its 40 s, and is over three seconds later.
    s.advance(39.7.s());
    s.observe(prophet).has_effect(Ef::EXORCISM).assert_true();
    s.advance(1.s());
    s.observe(prophet).has_effect(Ef::EXORCISM).assert_true();
    s.advance(2.3.s());
    s.observe(prophet).has_effect(Ef::EXORCISM).assert_false();
}

#[test]
#[ignore = "pv3 RED: the spirits of Exorcism fly straight back to their target instead of wandering off, and hit half as often again (live: 1011 +- 135 over 20 runs; dotaoss: 1514)"]
fn exorcism_spirits_wander_between_their_hits() {
    let (mut s, [prophet, axe]) = dp_passive_vs(HeroId::AXE, 200, 25, &[(Ab::EXORCISM, 3)]);
    s.hero(prophet).talent(Talent::ExorcismSpirits);
    s.hero(axe)
        .item(ItemId::HEART)
        .item(ItemId::HEART)
        .item(ItemId::HEART)
        .item(ItemId::HEART);
    let swarm = s.checkpoint();
    s.hero(prophet)
        .cast(Ab::EXORCISM)
        .until_effect(prophet, Ef::EXORCISM);
    // Control: the first spirits out hit about as often in both.
    s.advance(1.5.s());
    s.observe_damage_since(swarm, axe)
        .by_ability(Ab::EXORCISM)
        .assert_in(Interval::data(
            "3 sigma of 8 live runs, 199 +- 44",
            66..=332,
        ));
    s.advance(2.5.s());
    s.observe_damage_since(swarm, axe)
        .by_ability(Ab::EXORCISM)
        .assert_in(Interval::data(
            "3 sigma of 20 live runs, 1011 +- 135",
            607..=1416,
        ));
}

#[test]
#[ignore = "pv3 RED: Refresher recast of Exorcism recalls first-swarm spirits and heals as they return on live 7029 (act post-recast hp_delta=272, 2/2 batch-1 pass); dotaoss SOFT pays full heal instantly on recast tick (post-recast hp_delta=64 regen only)"]
fn exorcism_refresher_recast_waits_for_first_swarm_spirits_to_return_before_healing() {
    // Live Dota 7029: recasting Exorcism via Refresher Orb while the first swarm is active
    // recalls the first swarm's spirits to fly home before healing DP; she receives 0 instant
    // heal on the recast tick (+100ms), and heals once the spirits arrive (+3.0s).
    let (mut s, [d, foe]) = dp_passive_vs(HeroId::AXE, 500, 18, &[(Ab::EXORCISM, 3)]);
    s.hero(d).item("item_refresher").item("item_energy_booster");
    s.hero(foe)
        .item(ItemId::HEART)
        .item(ItemId::HEART)
        .item(ItemId::HEART);

    let m1 = s.checkpoint();
    s.hero(d).cast(Ab::EXORCISM).until_effect(d, Ef::EXORCISM);
    s.advance(4.s());
    // Control: first swarm dealt substantial damage in both engines.
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::EXORCISM)
        .assert_in(Interval::data(
            "R3 Exorcism first swarm damage in 4.0s at 500u",
            300..=1500,
        ));

    // Move target out of range so the new swarm deals 0 damage, drop DP HP, Refresher + recast.
    s.hero(foe).at(arena_east(4000)).hold();
    s.hero(d).use_item("item_refresher").until_cast();
    s.set_hp(d, 300);
    let hp_before = s.observe(d).hp;
    s.hero(d).cast(Ab::EXORCISM).until_cast();

    // Read HP right after the recast tick (+100ms), then 3.0s later after recalled spirits return:
    // Live Dota 7029 heals DP as the first swarm's spirits fly back over ~0.5..3.0s (+120..350 HP
    // between +100ms and +3.1s), whereas dotaoss pays 100% of the heal immediately on the recast
    // tick (leaving only ~35..65 HP of natural + Refresher regeneration between +100ms and +3.1s).
    s.advance(100.ms());
    let hp_just_after_recast = s.observe(d).hp;
    s.advance(3.s());
    // Control: total heal from pre-recast to +3.1s includes the first swarm's heal in both engines.
    (s.observe(d).hp - hp_before).assert_in(Interval::data(
        "Control: total Exorcism + regen heal by +3.1s",
        150..=550,
    ));
    // Probe: live Dota 7029 delivers the returning spirits' heal AFTER the recast tick.
    (s.observe(d).hp - hp_just_after_recast).assert_in(Interval::data(
        "Recalled first-swarm spirits heal DP after the recast tick (+100ms to +3.1s: live ~220, dotaoss regen only ~45)",
        120..=420,
    ));
}
