//! Elder Titan Astral Spirit tests: all ranks, CD while deployed, pass damage once-per-target,
//! creep & hero bonuses, L15R/L20R talents, 40% MS cap, Move/Return while disabled or TPing,
//! speed snapshot vs mirror, auto-return, Gleipnir, Scepter Debuff Immunity & backpack swap,
//! BKB, enemy illusions, and owner death (build 7029).

use dotaoss_proto::{
    AbilityId as Ab, ControlKind, DamageKind, EffectId as Ef, HeroId, ItemId, ItemSlot,
    StatusFlags, TalentSlot, Target, Team, Vec2,
};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::spirit_bear_at;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

use super::{SPIRIT_KEY, et_passive_vs, fx};

#[test]
fn elder_titan_astral_spirit_all_ranks_mana_pass_damage_and_hero_creep_buffs() {
    // Astral Spirit: mana 80/90/100/110, pass_damage 50 Magical (once per unit).
    // Hero bonus: +17/38/59/80 dmg, +4/5/6/7% MS; Creep bonus: +3/7/11/15 dmg, +1.5% MS.
    // Buff duration: 10.0s, Basic dispellable.
    let (mut s, [et, foe]) = et_passive_vs(HeroId::PUDGE, 450, 8, &[]);
    s.hero(foe).item(ItemId::HEART);
    let creep = s.spawn_demo_melee_creep(et, Team::Dire, arena_east(800));
    s.unit(creep).hold();

    // L8 ET base attack damage = 28 + (26 + 7*3) = 75.
    s.observe(et).attack_damage.assert_eq(75);
    s.observe(et).move_speed.assert_eq(fx(305));

    let ranks: [(i32, i32, i32, i32); 4] = [
        // (mana_cost, hero_dmg, creep_dmg, hero_ms_pct_x10)
        (80, 17, 3, 40),
        (90, 38, 7, 50),
        (100, 59, 11, 60),
        (110, 80, 15, 70),
    ];

    for (mana_cost, hero_dmg, creep_dmg, hero_ms_x10) in ranks {
        s.hero(et)
            .learn(Ab::ANCESTRAL_SPIRIT, 1)
            .refresh_hero(true, true)
            .dispel(false, true)
            .set_vitals(None, Some(300));
        s.hero(foe).set_pools(100, 100);
        s.unit(creep).set_vitals(Some(550), None);
        s.advance(100.ms());

        let m = s.checkpoint();
        s.hero(et)
            .cast_on(Ab::ANCESTRAL_SPIRIT, arena_east(450))
            .until_cast();
        s.observe(et).mana.assert_in(Interval::data(
            "Astral Spirit mana cost spent",
            (300 - mana_cost)..=(300 - mana_cost + 3),
        ));

        let sp = s.summoned(et, Ab::ANCESTRAL_SPIRIT, SPIRIT_KEY, 0);
        s.advance(150.ms());
        // Pass damage on L1 Pudge (27% MR): 50 * 0.73 = 36.5 -> 36..=37.
        s.observe_damage_since(m, foe)
            .by_ability(Ab::ANCESTRAL_SPIRIT)
            .assert_in(Interval::data(
                "Astral Spirit 50 Magical pass dmg vs 27% MR Pudge",
                36..=37,
            ));

        // Move through creep at +800, stop cleanly, then return over foe -> foe takes NO 2nd pass hit.
        s.unit(sp).move_to(arena_east(800)).until_arrived();
        s.unit(sp).stop();
        s.advance(100.ms());
        s.unit(sp).move_to(arena_east(450)).until_arrived();
        s.unit(sp).stop();
        s.advance(100.ms());
        s.observe_damage_since(m, foe)
            .by_ability(Ab::ANCESTRAL_SPIRIT)
            .assert_in(Interval::data(
                "Foe takes pass damage only ONCE per Spirit cast",
                36..=37,
            ));

        // Recall Spirit -> ET receives 1 hero + 1 creep bonus!
        s.hero(et)
            .cast(Ab::RETURN_SPIRIT)
            .until_effect(et, Ef::ANCESTRAL_SPIRIT_BUFF);
        s.observe(et)
            .attack_damage
            .assert_eq(75 + hero_dmg + creep_dmg);
        s.observe(et).move_speed.assert_ratio(
            305 * (1000 + hero_ms_x10 + 15),
            1000,
            "Astral Spirit 1 hero + 1 creep MS%",
        );
    }

    // Basic dispel removes Astral Spirit buff.
    s.hero(et).dispel(false, true);
    s.advance(100.ms());
    s.observe(et)
        .has_effect(Ef::ANCESTRAL_SPIRIT_BUFF)
        .assert_false();
    s.observe(et).attack_damage.assert_eq(75);
}

#[test]
fn elder_titan_astral_spirit_cooldown_starts_on_cast_while_deployed() {
    // Control: mana is spent on cast (both engines); on live Dota 7029, ANCESTRAL_SPIRIT
    // enters its 23/21/19/17s cooldown immediately while Spirit is deployed.
    let (mut s, [et, _]) = et_passive_vs(HeroId::PUDGE, 900, 8, &[]);
    for (rank_cd, mana_cost) in [(23u64, 80i32), (21, 90), (19, 100), (17, 110)] {
        s.hero(et)
            .learn(Ab::ANCESTRAL_SPIRIT, 1)
            .refresh_hero(true, true)
            .set_vitals(None, Some(300));
        s.hero(et)
            .cast_on(Ab::ANCESTRAL_SPIRIT, arena_east(400))
            .until_cast();
        // Control: cast succeeded and spent mana in both engines.
        s.observe(et).mana.assert_in(Interval::data(
            "Astral Spirit mana spent control",
            (300 - mana_cost)..=(300 - mana_cost + 3),
        ));
        s.observe(et)
            .ability(Ab::ANCESTRAL_SPIRIT)
            .cooldown
            .assert_in(Interval::data(
                "Astral Spirit CD active immediately on cast",
                (rank_cd * 1000 - 400).ms()..=(rank_cd * 1000).ms(),
            ));
        s.hero(et).cast(Ab::RETURN_SPIRIT);
        s.advance(800.ms());
    }
}

#[test]
fn elder_titan_astral_spirit_l15r_l20r_talents_and_40_pct_ms_cap() {
    // L15R: +3.5% hero MS (R4: 7% -> 10.5%); L20R: +30 hero dmg (R4: 80 -> 110).
    // Space f1 at +300 and f2 at +700 (> 275+24u from +300) so casting at +300 hits ONLY f1!
    // Sweeping through all 4 heroes: 4 * 10.5% = 42.0% -> capped at 40% (305 * 1.40 = 427 MS)!
    let (mut s, [et, f1, f2, f3, f4]) = TestServer::arena([
        Seat::rad(HeroId::ELDER_TITAN)
            .level(20)
            .learn(Ab::ANCESTRAL_SPIRIT, 4)
            .talent(TalentSlot::of::<3>())
            .talent(TalentSlot::of::<5>()),
        Seat::dire(HeroId::PUDGE).east(300),
        Seat::dire(HeroId::LION).east(700),
        Seat::dire(HeroId::SVEN).east(850),
        Seat::dire(HeroId::CRYSTAL_MAIDEN).east(1000),
    ])
    .passive()
    .build();

    let _ = (f1, f2, f3, f4);
    // L20 ET base avg dmg = 28 + (26 + 19*3) = 111.
    s.observe(et).attack_damage.assert_eq(111);

    // 1 hero hit: +110 dmg, +10.5% MS (305 * 1105 / 1000 = 337.025).
    s.hero(et)
        .cast_on(Ab::ANCESTRAL_SPIRIT, arena_east(300))
        .until_cast();
    let _sp1 = s.summoned(et, Ab::ANCESTRAL_SPIRIT, SPIRIT_KEY, 0);
    s.hero(et)
        .cast(Ab::RETURN_SPIRIT)
        .until_effect(et, Ef::ANCESTRAL_SPIRIT_BUFF);
    s.observe(et).attack_damage.assert_eq(111 + 110);
    s.observe(et)
        .move_speed
        .assert_ratio(305 * 1105, 1000, "R4+L15R 1 hero = +10.5% MS");

    // Sweep all 4 enemy heroes: 4 * 10.5% = 42% -> capped at 40% (427 MS), +440 dmg.
    s.hero(et).refresh_hero(true, true).dispel(false, true);
    s.advance(100.ms());
    s.hero(et)
        .cast_on(Ab::ANCESTRAL_SPIRIT, arena_east(300))
        .until_cast();
    let sp2 = s.summoned(et, Ab::ANCESTRAL_SPIRIT, SPIRIT_KEY, 0);
    s.unit(sp2).move_to(arena_east(1000)).until_arrived();
    s.unit(sp2).stop();
    s.advance(100.ms());
    s.hero(et)
        .cast(Ab::RETURN_SPIRIT)
        .until_effect(et, Ef::ANCESTRAL_SPIRIT_BUFF);
    s.observe(et).attack_damage.assert_eq(111 + 440);
    s.observe(et).move_speed.assert_eq(fx(427));

    // Buff duration timeline: still active at 9.5s, expired at 10.4s.
    s.advance(9.5.s());
    s.observe(et)
        .has_effect(Ef::ANCESTRAL_SPIRIT_BUFF)
        .assert_true();
    s.advance(900.ms());
    s.observe(et)
        .has_effect(Ef::ANCESTRAL_SPIRIT_BUFF)
        .assert_false();
}

#[test]
fn elder_titan_astral_spirit_spawn_speed_auto_return_and_disabled_commands() {
    // 1. Spirit spawns with ET's current move speed (320 with Wind Lace).
    // 2. Move Spirit and Return Spirit work while ET is stunned & silenced.
    // 3. Auto-return after spirit_duration (10.0s).
    let (mut s, [et, foe]) = et_passive_vs(HeroId::PUDGE, 500, 8, &[(Ab::ANCESTRAL_SPIRIT, 4)]);
    s.hero(et).item(ItemId::WIND_LACE);
    s.observe(et).move_speed.assert_eq(fx(320));

    s.hero(et)
        .cast_on(Ab::ANCESTRAL_SPIRIT, arena_east(300))
        .until_cast();
    let sp1 = s.summoned(et, Ab::ANCESTRAL_SPIRIT, SPIRIT_KEY, 0);
    s.observe(sp1).move_speed.assert_eq(fx(320));

    // Stun + Silence ET -> Move Spirit & Return Spirit STILL work!
    s.hero(et)
        .stun_self(3.s())
        .control(Target::None, ControlKind::Silence, 3.s());
    s.observe(et).stunned.assert_true();
    s.observe(et).silenced.assert_true();
    s.hero(et).cast_on(Ab::MOVE_SPIRIT, arena_east(500));
    s.advance(800.ms());
    s.observe(sp1).pos.assert_within(
        arena_east(500),
        Interval::data(
            "Move Spirit works while ET is stunned & silenced",
            fx(0)..=fx(40),
        ),
    );
    s.hero(et)
        .cast(Ab::RETURN_SPIRIT)
        .until_effect(et, Ef::ANCESTRAL_SPIRIT_BUFF);
    s.wait_status_end(et, StatusFlags::STUNNED);

    // Auto-return after 10.0s without manual Return Spirit.
    s.hero(et).refresh_hero(true, true).dispel(false, true);
    s.advance(100.ms());
    s.hero(et)
        .cast_on(Ab::ANCESTRAL_SPIRIT, arena_east(500))
        .until_cast();
    let sp2 = s.summoned(et, Ab::ANCESTRAL_SPIRIT, SPIRIT_KEY, 0);
    s.advance(9.5.s());
    s.observe(sp2).alive.assert_true();
    s.observe(et)
        .has_effect(Ef::ANCESTRAL_SPIRIT_BUFF)
        .assert_false();
    s.wait_effect(et, Ef::ANCESTRAL_SPIRIT_BUFF);
    let _ = foe;
}

#[test]
fn elder_titan_astral_spirit_snapshots_owner_move_speed_at_spawn() {
    // Control: ET gains Wind Lace (+15 MS -> 320) after deploying Spirit at 305 MS.
    // Live Dota 7029: ET is 320 MS, already-deployed Spirit remains 305 MS!
    // DotaOSS: SummonMirror::Pace updates deployed Spirit live to 320 MS.
    let (mut s, [et, _]) = et_passive_vs(HeroId::PUDGE, 900, 8, &[(Ab::ANCESTRAL_SPIRIT, 4)]);
    s.observe(et).move_speed.assert_eq(fx(305));

    s.hero(et)
        .cast_on(Ab::ANCESTRAL_SPIRIT, arena_east(300))
        .until_cast();
    let sp = s.summoned(et, Ab::ANCESTRAL_SPIRIT, SPIRIT_KEY, 0);
    s.observe(sp).move_speed.assert_eq(fx(305));

    // Positive control: ET gains Wind Lace -> 320 MS in both engines.
    s.hero(et).item(ItemId::WIND_LACE);
    s.advance(100.ms());
    s.observe(et).move_speed.assert_eq(fx(320));
    // Already-deployed Spirit keeps its snapshotted 305 MS in live Dota 7029!
    s.observe(sp).move_speed.assert_eq(fx(305));
}

#[test]
fn elder_titan_astral_spirit_radius_gleipnir() {
    // Radius: 275 + hull 24 = 299; Gleipnir (+60) -> 335 + 24 = 359.
    // All heroes placed on the clear east-west corridor (east 0..=1400), >=100u apart.
    let (mut s, [et, foe_near, foe_gleip, foe_out]) = TestServer::arena([
        Seat::rad(HeroId::ELDER_TITAN)
            .east(500)
            .level(8)
            .learn(Ab::ANCESTRAL_SPIRIT, 4),
        Seat::dire(HeroId::PUDGE).east(220), // 280u west of +500 (inside 299)
        Seat::dire(HeroId::PUDGE).east(835), // 335u east of +500 (outside 299, inside 359)
        Seat::dire(HeroId::PUDGE).east(950), // 450u east of +500 (outside 359)
    ])
    .passive()
    .build();

    // Cast at +500: foe_near (280u) hit, foe_gleip (335u) & foe_out (450u) missed.
    let m1 = s.checkpoint();
    s.hero(et)
        .cast_on(Ab::ANCESTRAL_SPIRIT, arena_east(500))
        .until_cast();
    let _sp1 = s.summoned(et, Ab::ANCESTRAL_SPIRIT, SPIRIT_KEY, 0);
    s.advance(150.ms());
    s.observe_damage_since(m1, foe_near)
        .by_ability(Ab::ANCESTRAL_SPIRIT)
        .assert_in(Interval::data("280u within 275+24 Spirit radius", 36..=37));
    s.observe_damage_since(m1, foe_gleip)
        .by_ability(Ab::ANCESTRAL_SPIRIT)
        .assert_eq(0);
    s.observe_damage_since(m1, foe_out)
        .by_ability(Ab::ANCESTRAL_SPIRIT)
        .assert_eq(0);

    s.hero(et)
        .cast(Ab::RETURN_SPIRIT)
        .until_effect(et, Ef::ANCESTRAL_SPIRIT_BUFF);
    s.hero(et).item("item_gungir").refresh_hero(true, true);
    s.advance(100.ms());

    // With Gleipnir (+60 -> 335+24 = 359): foe_gleip (335u) now hit, foe_out (450u) still missed!
    let m2 = s.checkpoint();
    s.hero(et)
        .cast_on(Ab::ANCESTRAL_SPIRIT, arena_east(500))
        .until_cast();
    let _sp2 = s.summoned(et, Ab::ANCESTRAL_SPIRIT, SPIRIT_KEY, 0);
    s.advance(150.ms());
    s.observe_damage_since(m2, foe_gleip)
        .by_ability(Ab::ANCESTRAL_SPIRIT)
        .assert_in(Interval::data(
            "335u within 335+24 Gleipnir Spirit radius",
            36..=37,
        ));
    s.observe_damage_since(m2, foe_out)
        .by_ability(Ab::ANCESTRAL_SPIRIT)
        .assert_eq(0);
}

#[test]
fn elder_titan_astral_spirit_scepter_immunity_scales_per_hero_resists_magic_and_backpack_swap() {
    // Scepter: 2s Debuff Immunity per hero hit (+50% MR during immunity, undispellable by basic dispel).
    // 2 heroes hit -> 4.0s Debuff Immunity.
    // Backpacking Scepter BEFORE spirit returns -> NO Debuff Immunity granted!
    let (mut s, [et, f1, f2]) = TestServer::arena([
        Seat::rad(HeroId::ELDER_TITAN)
            .level(12)
            .learn(Ab::ANCESTRAL_SPIRIT, 4)
            .item("item_ultimate_scepter"),
        Seat::dire(HeroId::LION).east(350),
        Seat::dire(HeroId::PUDGE).east(650),
    ])
    .passive()
    .build();

    // 1. Hit 2 heroes with Scepter active -> 4.0s Debuff Immunity + 50% MR.
    s.hero(et)
        .cast_on(Ab::ANCESTRAL_SPIRIT, arena_east(350))
        .until_cast();
    let sp1 = s.summoned(et, Ab::ANCESTRAL_SPIRIT, SPIRIT_KEY, 0);
    s.unit(sp1).move_to(arena_east(650)).until_arrived();
    s.unit(sp1).stop();
    s.advance(100.ms());
    s.hero(et)
        .cast(Ab::RETURN_SPIRIT)
        .until_effect(et, Ef::ANCESTRAL_SPIRIT_BUFF);
    s.observe(et).debuff_immune.assert_true();

    // L12 ET INT = 40.6 + 10 (Scepter) = 50.6 -> base MR = 25% + 50.6*0.125% = 31.325%,
    // +50% immunity MR multiplicative -> mult = (1 - 0.31325) * 0.50 = 0.343375 -> 1000 Magical = 343..=345!
    let m_mr = s.checkpoint();
    s.hero(f1).hit(et, 1000, DamageKind::Magical);
    s.observe_damage_since(m_mr, et).assert_in(Interval::data(
        "1000 Magical hit vs L12 ET + Scepter (50% immunity MR -> 343..=345)",
        342..=346,
    ));

    // Basic dispel removes ANCESTRAL_SPIRIT_BUFF but NOT Debuff Immunity!
    s.hero(et).dispel(false, true);
    s.advance(100.ms());
    s.observe(et).debuff_immune.assert_true();

    // Still immune at 3.5s, expires by 4.3s (2 heroes * 2s = 4.0s).
    s.advance(3.4.s());
    s.observe(et).debuff_immune.assert_true();
    s.advance(800.ms());
    s.observe(et).debuff_immune.assert_false();

    // 2. Backpack Scepter BEFORE spirit returns -> NO Debuff Immunity granted on return!
    s.hero(et).refresh_hero(true, true).set_pools(100, 100);
    s.hero(et)
        .cast_on(Ab::ANCESTRAL_SPIRIT, arena_east(350))
        .until_cast();
    let _sp2 = s.summoned(et, Ab::ANCESTRAL_SPIRIT, SPIRIT_KEY, 0);
    s.hero(et)
        .move_item_to("item_ultimate_scepter", ItemSlot::of::<6>());
    s.hero(et)
        .cast(Ab::RETURN_SPIRIT)
        .until_effect(et, Ef::ANCESTRAL_SPIRIT_BUFF);
    s.observe(et).debuff_immune.assert_false();
    let _ = f2;
}

#[test]
fn elder_titan_astral_spirit_bkb_pierce_grants_full_hero_buff_and_immunity() {
    // BKB'd enemy hero still grants full hero buff (+80 dmg) and Scepter Debuff Immunity.
    let (mut s, [et, foe]) = TestServer::arena([
        Seat::rad(HeroId::ELDER_TITAN)
            .level(12)
            .learn(Ab::ANCESTRAL_SPIRIT, 4)
            .scepter(),
        Seat::dire(HeroId::PUDGE)
            .east(400)
            .item("item_black_king_bar"),
    ])
    .passive()
    .build();

    // L12 ET base avg dmg = 28 + (26 + 11*3) = 87.
    s.observe(et).attack_damage.assert_eq(87);

    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.hero(et)
        .cast_on(Ab::ANCESTRAL_SPIRIT, arena_east(400))
        .until_cast();
    let _sp = s.summoned(et, Ab::ANCESTRAL_SPIRIT, SPIRIT_KEY, 0);
    s.hero(et)
        .cast(Ab::RETURN_SPIRIT)
        .until_effect(et, Ef::ANCESTRAL_SPIRIT_BUFF);
    s.observe(et).attack_damage.assert_eq(87 + 80);
    s.observe(et).debuff_immune.assert_true();
}

#[test]
fn elder_titan_astral_spirit_ignores_enemy_illusions() {
    // Positive control: hitting a real enemy hero grants +80 dmg and ANCESTRAL_SPIRIT_BUFF in both engines.
    // Hitting ONLY 2 enemy Manta illusions:
    //   Live Dota 7029: grants NO buff (has_effect == false, attack_damage stays 87).
    //   DotaOSS: counts illusions as creeps (+30 dmg -> 117, has_effect == true).
    let (mut s, [et, foe]) = TestServer::arena([
        Seat::rad(HeroId::ELDER_TITAN)
            .level(12)
            .learn(Ab::ANCESTRAL_SPIRIT, 4),
        Seat::dire(HeroId::PUDGE).east(400).item(ItemId::MANTA),
    ])
    .passive()
    .build();

    // Positive control on real hero (+80 dmg).
    s.hero(et)
        .cast_on(Ab::ANCESTRAL_SPIRIT, arena_east(400))
        .until_cast();
    let _sp1 = s.summoned(et, Ab::ANCESTRAL_SPIRIT, SPIRIT_KEY, 0);
    s.hero(et)
        .cast(Ab::RETURN_SPIRIT)
        .until_effect(et, Ef::ANCESTRAL_SPIRIT_BUFF);
    s.observe(et).attack_damage.assert_eq(87 + 80);

    // Clear buff, spawn Manta illusions, move real foe away FIRST, touch ONLY the 2 illusions.
    s.hero(et).refresh_hero(true, true).dispel(false, true);
    s.hero(foe).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let i0 = s.illusion(foe, 0);
    let i1 = s.illusion(foe, 1);
    s.hero(foe).at(arena_east(1500));
    s.unit(i0).hold().at(arena_east(400));
    s.unit(i1).hold().at(arena_east(500));
    s.advance(100.ms());

    s.hero(et)
        .cast_on(Ab::ANCESTRAL_SPIRIT, arena_east(450))
        .until_cast();
    let _sp2 = s.summoned(et, Ab::ANCESTRAL_SPIRIT, SPIRIT_KEY, 0);
    s.advance(150.ms());
    s.hero(et).cast(Ab::RETURN_SPIRIT);
    // 450u / 900 u/s = 0.5s flight -> wait 1.2s for return to complete.
    s.advance(1.2.s());
    s.observe(et)
        .has_effect(Ef::ANCESTRAL_SPIRIT_BUFF)
        .assert_false();
    s.observe(et).attack_damage.assert_eq(87);
}

#[test]
fn elder_titan_astral_spirit_leaves_play_when_owner_dies() {
    // When Elder Titan dies, live Dota 7029 hides the deployed Astral Spirit off the map
    // (`modifier_elder_titan_ancestral_spirit_hidden`, ~12000u away within 0.4s) while dotaoss
    // despawns it; either way the Spirit's Natural Order magic-resistance aura stops reaching
    // enemies once the 1.0s aura linger runs out.
    // Pudge stands 200u from the Spirit and 1200u from ET (outside ET's 375u armor aura).
    let (mut s, [et, foe]) = et_passive_vs(
        HeroId::PUDGE,
        1200,
        10,
        &[(Ab::ANCESTRAL_SPIRIT, 4), (Ab::NATURAL_ORDER, 4)],
    );
    s.hero(et)
        .cast_on(Ab::ANCESTRAL_SPIRIT, arena_east(1000))
        .until_cast();
    s.wait_effect(foe, Ef::NATURAL_ORDER_MAGIC_RESIST);
    s.observe(foe)
        .has_effect(Ef::NATURAL_ORDER_ARMOR)
        .assert_false();

    s.hero(et).suicide();
    s.wait_death(et);
    s.advance(1.5.s());
    s.observe(foe)
        .has_effect(Ef::NATURAL_ORDER_MAGIC_RESIST)
        .assert_false();
}

#[test]
fn elder_titan_astral_spirit_return_does_not_cancel_tp_scroll() {
    // Return Spirit has IGNORE_CHANNEL: recalling Spirit during TP Scroll channel keeps TP running!
    let (mut s, [et, foe]) = TestServer::arena([
        Seat::rad(HeroId::ELDER_TITAN)
            .level(8)
            .learn(Ab::ANCESTRAL_SPIRIT, 4)
            .item(ItemId::TOWN_PORTAL_SCROLL),
        Seat::dire(HeroId::PUDGE).east(400),
    ])
    .passive()
    .build();

    s.hero(et).refresh_hero(true, true);
    s.hero(et)
        .cast_on(Ab::ANCESTRAL_SPIRIT, arena_east(400))
        .until_cast();
    let _sp = s.summoned(et, Ab::ANCESTRAL_SPIRIT, SPIRIT_KEY, 0);

    let start_pos = arena_east(0);
    // Target Radiant fountain (1760, 2278 in DotaOSS coords).
    s.hero(et)
        .use_item_on(ItemId::TOWN_PORTAL_SCROLL, Vec2::from_ints(1760, 2278));
    s.advance(500.ms());
    s.hero(et)
        .cast(Ab::RETURN_SPIRIT)
        .until_effect(et, Ef::ANCESTRAL_SPIRIT_BUFF);
    // TP channel completes ~3.0s from start -> ET relocates far away from start_pos!
    s.advance(3.2.s());
    s.observe(et).pos.assert_outside(start_pos, fx(2000));
    let _ = foe;
}

#[test]
fn elder_titan_astral_spirit_scepter_return_basic_dispels_owner() {
    // Live Dota 7029: when Astral Spirit returns to Elder Titan with Aghanim's Scepter after
    // passing through an enemy hero, it applies a Basic Dispel (removing Crystal Nova slow).
    let (mut s, [et, cm]) = TestServer::arena([
        Seat::rad(HeroId::ELDER_TITAN)
            .level(18)
            .learn(Ab::ANCESTRAL_SPIRIT, 4)
            .scepter(),
        Seat::dire(HeroId::CRYSTAL_MAIDEN)
            .east(350)
            .level(10)
            .learn(Ab::CRYSTAL_NOVA, 4),
    ])
    .passive()
    .build();

    s.hero(et)
        .cast_on(Ab::ANCESTRAL_SPIRIT, arena_east(350))
        .until_cast();
    s.hero(cm)
        .cast_on(Ab::CRYSTAL_NOVA, arena_east(0))
        .until_effect(et, Ef::CRYSTAL_NOVA);
    // Positive control: ET is slowed by Crystal Nova right before Spirit returns.
    s.observe(et).has_effect(Ef::CRYSTAL_NOVA).assert_true();

    s.hero(et)
        .cast(Ab::RETURN_SPIRIT)
        .until_effect(et, Ef::ANCESTRAL_SPIRIT_BUFF);
    // Positive control: Scepter Debuff Immunity was granted from passing through enemy hero.
    s.observe(et).debuff_immune.assert_true();
    // Basic Dispel on Scepter return immediately clears Crystal Nova.
    s.observe(et).has_effect(Ef::CRYSTAL_NOVA).assert_false();
}

#[test]
fn elder_titan_return_spirit_preserves_shadow_blade_invisibility() {
    // Live Dota 7029: commanding Return Spirit while invisible under Shadow Blade does not break
    // Elder Titan's invisibility.
    let (mut s, [et, _foe]) = TestServer::arena([
        Seat::rad(HeroId::ELDER_TITAN)
            .level(18)
            .learn(Ab::ANCESTRAL_SPIRIT, 4)
            .item("item_invis_sword"),
        Seat::dire(HeroId::AXE).east(500),
    ])
    .passive()
    .build();

    s.hero(et)
        .cast_on(Ab::ANCESTRAL_SPIRIT, arena_east(500))
        .until_cast();
    s.hero(et).use_item("item_invis_sword").until_cast();
    s.advance(500.ms());
    s.observe(et).invisible.assert_true();

    s.hero(et)
        .cast(Ab::RETURN_SPIRIT)
        .until_effect(et, Ef::ANCESTRAL_SPIRIT_BUFF);
    s.observe(et).invisible.assert_true();
}

/// Astral Spirit brings 80 damage back for a hero and 15 for a creep at rank 4.
#[test]
#[ignore = "pv3 RED: Astral Spirit counts a Spirit Bear as a hero (live +80 damage; dotaoss +15)"]
fn astral_spirit_counts_a_spirit_bear_as_a_hero() {
    let (mut s, [et, druid]) = TestServer::arena([
        Seat::rad(HeroId::ELDER_TITAN)
            .level(12)
            .learn(Ab::ANCESTRAL_SPIRIT, 4),
        Seat::dire(HeroId::LONE_DRUID).east(1400).level(12),
    ])
    .passive()
    .build();
    spirit_bear_at(&mut s, druid, arena_east(450));
    s.observe(et).attack_damage.assert_eq(87);

    s.hero(et)
        .cast_on(Ab::ANCESTRAL_SPIRIT, arena_east(450))
        .until_cast();
    s.summoned(
        et,
        Ab::ANCESTRAL_SPIRIT,
        "npc_dota_elder_titan_ancestral_spirit",
        0,
    );
    s.advance(200.ms());
    s.hero(et)
        .cast(Ab::RETURN_SPIRIT)
        .until_effect(et, Ef::ANCESTRAL_SPIRIT_BUFF);
    s.observe(et).attack_damage.assert_eq(87 + 80);
}
