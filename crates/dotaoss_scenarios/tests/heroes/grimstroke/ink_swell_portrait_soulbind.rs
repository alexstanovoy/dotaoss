//! Ink Swell (`grimstroke_spirit_walk`), Dark Portrait (`grimstroke_dark_portrait`),
//! and Soulbind (`grimstroke_soul_chain`) tests (7.42a build 7029).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::prelude::{dire, duel};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, UnitHandle, arena_east, offset};

use super::{fx, grim_passive_vs};
use dotaoss_scenarios::helpers::{ab_key, idle_spirit_bear_at, night_arena};
use dotaoss_testkit::SeatHandle;
use dotaoss_testkit::arena_offset;

#[test]
fn ink_swell_all_four_ranks_ms_tendrils_expiry_stun_and_talents() {
    // Ranks 1..=4: MS +20% (L15L TalentSlot::of::<2>() +15% -> +35%), radius 375 (L25R TalentSlot::of::<7>() +150 -> 525),
    // tick_rate 0.2s, damage_per_tick [6, 9, 12, 15], max_damage [120, 200, 280, 360],
    // max_stun [1.6, 2.0, 2.4, 2.8]s, CD [27, 24, 21, 18]s (L10L TalentSlot::of::<0>() -4s -> 14s).
    let (mut s, [grim, foe]) = grim_passive_vs(HeroId::LION, 200, 25, &[(Ab::INK_SWELL, 1)]);
    s.hero(foe).item(ItemId::HEART).item(ItemId::HEART);

    // R1: CD 27s, +20% MS (290 * 1.2 = 348), 15 ticks * 6 = 90 + 120 burst = 210 raw (~163 w/ per-tick ceil).
    let m1 = s.checkpoint();
    s.hero(grim)
        .cast_on(Ab::INK_SWELL, grim)
        .until_effect(grim, Ef::INK_SWELL_BUFF);
    s.observe(grim).move_speed.assert_eq(fx(348));
    s.observe(grim)
        .ability(Ab::INK_SWELL)
        .cooldown
        .assert_in(Interval::data("R1 Ink Swell 27s CD", 25.s()..=27.s()));

    // Mid-beat timeline reads at 1.1s, 2.1s, and post-expiry 3.25s!
    s.advance(1.1.s());
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::INK_SWELL)
        .assert_in(Interval::data(
            "R1 Ink Swell tendrils at 1.1s (~5 ticks)",
            18..=34,
        ));
    s.advance(1.s()); // 2.1s
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::INK_SWELL)
        .assert_in(Interval::data(
            "R1 Ink Swell tendrils at 2.1s (~10 ticks)",
            38..=60,
        ));
    s.advance(1.15.s()); // 3.25s: burst landed + 1.6s stun active
    s.observe(foe).stunned.assert_true();
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::INK_SWELL)
        .assert_in(Interval::data(
            "R1 Ink Swell total (210 raw vs Lion MR -> 163)",
            155..=168,
        ));
    s.advance(1.8.s());
    s.observe(foe).stunned.assert_false();

    // Level to R4 + L10L (-4s CD -> 14s), L15L (+15% MS -> +35% = 391.5), L20L (prereq), L25R (+150 radius -> 525).
    s.hero(grim)
        .learn(Ab::INK_SWELL, 3)
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<2>())
        .talent(TalentSlot::of::<4>())
        .talent(TalentSlot::of::<7>())
        .refresh();
    // Place foe at 480u (outside bare 375+24=399, inside L25R 525+24=549!).
    s.hero(foe).at(arena_east(480)).hold();
    let m4 = s.checkpoint();
    s.hero(grim)
        .cast_on(Ab::INK_SWELL, grim)
        .until_effect(grim, Ef::INK_SWELL_BUFF);
    s.observe(grim)
        .move_speed
        .assert_ratio(783, 2, "R4 + L15L (+35% MS) = 290 * 1.35 = 391.5");
    s.observe(grim)
        .ability(Ab::INK_SWELL)
        .cooldown
        .assert_in(Interval::data("R4 + L10L (-4s CD) = 14s", 12.s()..=14.s()));

    s.advance(3.25.s());
    s.observe(foe).stunned.assert_true();
    // R4 total: 15*15 + 360 = 585 raw * 0.72625 = ~425!
    s.observe_damage_since(m4, foe)
        .by_ability(Ab::INK_SWELL)
        .assert_in(Interval::data(
            "R4 Ink Swell total at 480u with L25R +150 radius (585 raw vs Lion MR)",
            410..=445,
        ));
    // Stun lasts 2.8s: still stunned at 2.4s, gone by 3.1s.
    s.advance(2.3.s());
    s.observe(foe).stunned.assert_true();
    s.advance(800.ms());
    s.observe(foe).stunned.assert_false();
}

#[test]
fn ink_swell_gleipnir_aoe_widening() {
    // Gleipnir (+75 AoE) widens Ink Swell radius 375 -> 450 (+24 hull = 474; target at 430u).
    let (mut s, [grim, foe]) = grim_passive_vs(HeroId::LION, 430, 10, &[(Ab::INK_SWELL, 4)]);
    s.hero(foe).item(ItemId::HEART);

    let m1 = s.checkpoint();
    s.hero(grim)
        .cast_on(Ab::INK_SWELL, grim)
        .until_effect(grim, Ef::INK_SWELL_BUFF);
    s.advance(3.2.s());
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::INK_SWELL)
        .assert_eq(0);

    s.hero(grim).item("item_gungir").refresh();
    let m2 = s.checkpoint();
    s.hero(grim)
        .cast_on(Ab::INK_SWELL, grim)
        .until_effect(grim, Ef::INK_SWELL_BUFF);
    s.advance(3.2.s());
    s.observe_damage_since(m2, foe)
        .by_ability(Ab::INK_SWELL)
        .assert_in(Interval::data(
            "Gleipnir widens Ink Swell 375 -> 450 to hit 430u",
            410..=445,
        ));
}

#[test]
fn ink_swell_kaya_backpack_mid_buff_spell_amp() {
    // Control: Kaya carried throughout 3s Ink Swell (446 live / 458 dotaoss).
    // Backpacking Kaya right after cast: live Dota 7029 drops to unamped (416).
    let (mut s, [grim, foe]) = grim_passive_vs(HeroId::LION, 200, 10, &[(Ab::INK_SWELL, 4)]);
    s.hero(grim).item(ItemId::KAYA);
    s.hero(foe).item(ItemId::HEART);
    s.advance(100.ms());

    let m_ctrl = s.checkpoint();
    s.hero(grim)
        .cast_on(Ab::INK_SWELL, grim)
        .until_effect(grim, Ef::INK_SWELL_BUFF);
    s.advance(3.3.s());
    s.observe_damage_since(m_ctrl, foe)
        .by_ability(Ab::INK_SWELL)
        .assert_in(Interval::data(
            "Control: Ink Swell with Kaya carried (+6%)",
            440..=465,
        ));

    s.hero(grim).refresh();
    let m_bp = s.checkpoint();
    s.hero(grim)
        .cast_on(Ab::INK_SWELL, grim)
        .until_effect(grim, Ef::INK_SWELL_BUFF);
    s.hero(grim).backpack(ItemId::KAYA, 0);
    s.advance(3.3.s());
    s.observe_damage_since(m_bp, foe)
        .by_ability(Ab::INK_SWELL)
        .assert_in(Interval::data(
            "Ink Swell reads Kaya dynamically (416 unamped vs 458 snapshotted)",
            410..=436,
        ));
}

#[test]
fn ink_swell_shard_basic_dispel_and_bonus_damage() {
    // Shard: Basic Dispel on cast + +40% Ink Swell damage!
    // L15 foe Grimstroke (MR 34.78% -> mult 0.6522):
    //   Bare R4 = 585 * 0.6522 = 381; Shard (+40%) = 819 * 0.6522 = 534!
    let (mut s, [grim, foe]) = TestServer::arena([
        Seat::rad(HeroId::GRIMSTROKE)
            .level(15)
            .learn(Ab::INK_SWELL, 4),
        Seat::dire(HeroId::GRIMSTROKE)
            .east(200)
            .level(15)
            .learn(Ab::STROKE_OF_FATE, 4)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // Control without Shard: bare R4 damage ~381.
    let m0 = s.checkpoint();
    s.hero(grim)
        .cast_on(Ab::INK_SWELL, grim)
        .until_effect(grim, Ef::INK_SWELL_BUFF);
    s.advance(3.3.s());
    s.observe_damage_since(m0, foe)
        .by_ability(Ab::INK_SWELL)
        .assert_in(Interval::data(
            "Control: bare R4 Ink Swell vs L15 Grimstroke",
            370..=400,
        ));

    // Wait for 2.8s Ink Swell stun on foe to expire before foe casts Stroke of Fate!
    s.advance(3.s());
    s.hero(grim).shard().refresh();
    s.hero(foe)
        .cast_on(Ab::STROKE_OF_FATE, arena_east(0))
        .until_effect(grim, Ef::STROKE_OF_FATE_SLOW);
    s.observe(grim)
        .has_effect(Ef::STROKE_OF_FATE_SLOW)
        .assert_true();

    let m1 = s.checkpoint();
    s.hero(grim)
        .cast_on(Ab::INK_SWELL, grim)
        .until_effect(grim, Ef::INK_SWELL_BUFF);
    s.observe(grim)
        .has_effect(Ef::STROKE_OF_FATE_SLOW)
        .assert_false();
    s.advance(3.3.s());
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::INK_SWELL)
        .assert_in(Interval::data(
            "Shard R4 Ink Swell (+40% dmg) vs L15 Grimstroke",
            520..=560,
        ));
}

#[test]
fn ink_swell_shard_heals_pre_mitigation_damage() {
    // Control: Shard R4 Ink Swell deals ~525..=555 post-MR damage to L15 Grimstroke (MR 34.78%, raw = 819).
    // Live Dota 7029 heals 40% of PRE-MITIGATION damage (819 * 0.40 = 328 + ~19 regen -> 338..=347 HP!).
    let (mut s, [grim, foe]) = TestServer::arena([
        Seat::rad(HeroId::GRIMSTROKE)
            .level(15)
            .learn(Ab::INK_SWELL, 4)
            .shard(),
        Seat::dire(HeroId::GRIMSTROKE)
            .east(200)
            .level(15)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    s.set_hp(grim, 300);
    let hp0 = s.observe(grim).hp;
    let m = s.checkpoint();
    s.hero(grim)
        .cast_on(Ab::INK_SWELL, grim)
        .until_effect(grim, Ef::INK_SWELL_BUFF);
    s.advance(3.3.s());
    s.observe_damage_since(m, foe)
        .by_ability(Ab::INK_SWELL)
        .assert_in(Interval::data(
            "Control: Shard R4 Ink Swell post-MR damage",
            520..=560,
        ));
    (s.observe(grim).hp - hp0).assert_in(Interval::data(
        "Shard Ink Swell heals 40% of raw 819 (~328) + 3.3s regen (~19) = 335..=365 HP",
        335..=365,
    ));
}

#[test]
fn ink_swell_creep_only_does_not_charge_burst_or_stun() {
    // Creeps alone take tendrils (15*15 = 225 raw), do NOT charge burst or stun!
    let (mut s, [grim, _]) = grim_passive_vs(HeroId::LION, 1200, 10, &[(Ab::INK_SWELL, 4)]);
    let creep = s.spawn_demo_melee_creep(grim, Team::Dire, arena_east(200));
    s.unit(creep).hold();

    let m = s.checkpoint();
    s.hero(grim)
        .cast_on(Ab::INK_SWELL, grim)
        .until_effect(grim, Ef::INK_SWELL_BUFF);
    s.advance(3.2.s());
    s.observe_damage_since(m, creep)
        .by_ability(Ab::INK_SWELL)
        .assert_in(Interval::data(
            "Ink Swell on melee creep only (tendrils 225, no hero burst)",
            210..=245,
        ));
    s.observe(creep).stunned.assert_false();
}

#[test]
fn dark_portrait_scepter_illusion_stats_diffusal_linkens_and_lotus() {
    // Use Dire Grimstroke as target so `s.illusion(owner, 0)` (which filters by owner's unit name
    // in VScript) binds BOTH the cast Portrait and the Lotus-reflected Portrait cleanly on live Dota.
    // Dark Portrait (Scepter): Debuff Immune, +25% MS (290 * 1.25 = 362.5), 50% Diffusal (20 mana burn),
    // blocked by Linken's, reflected by Lotus Orb without Scepter!
    // (Note: dotaoss_core names Dark Portrait's buff `modifier_grimstroke_dark_portrait_buff` instead
    // of live Dota's `modifier_grimstroke_scepter_buff`, so assert its observable gameplay properties!)
    let (mut s, [grim, foe, victim, foe_link]) = TestServer::arena([
        Seat::rad(HeroId::GRIMSTROKE)
            .level(18)
            .scepter()
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::GRIMSTROKE)
            .east(350)
            .item("item_diffusal_blade")
            .item(ItemId::LOTUS_ORB)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(550)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .offset(350, 220)
            .item(ItemId::LINKENS_SPHERE)
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. Linken's Sphere blocks Dark Portrait.
    s.hero(grim)
        .cast_on(Ab::DARK_PORTRAIT, foe_link)
        .until_cast();
    s.advance(150.ms());
    s.observe(foe_link)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_in(Interval::data(
            "Linken's consumed by Dark Portrait",
            10.s()..=14.s(),
        ));

    // 2. Cast Dark Portrait on foe (L1 Grimstroke MS 290 -> +25% = 362.5, Debuff Immune):
    s.hero(grim).refresh();
    s.hero(grim).cast_on(Ab::DARK_PORTRAIT, foe).until_cast();
    s.advance(150.ms());
    let ill = s.illusion(grim, 0);
    s.unit(ill).hold();
    s.observe(ill).alive.assert_true();
    s.observe(ill).debuff_immune.assert_true();
    s.observe(ill).move_speed.assert_ratio(
        725,
        2,
        "Dark Portrait Grimstroke MS 290 * 1.25 = 362.5",
    );

    // 3. Portrait attack burns 20 mana (50% of Diffusal's 40 mana burn)!
    // L1 Lion max mana = 303 -> after 1 Portrait hit, mana = 283 (282..=286 with regen).
    s.unit(ill).attack(victim).until_hit_on(victim);
    s.unit(ill).stop();
    s.observe(victim).mana.assert_in(Interval::data(
        "Dark Portrait 50% Diffusal burns 20 mana from 303 -> 283",
        282..=286,
    ));

    // 4. Lotus Orb reflects Dark Portrait back onto Grimstroke even without Scepter!
    s.hero(grim).refresh();
    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();
    s.hero(grim).cast_on(Ab::DARK_PORTRAIT, foe).until_cast();
    s.advance(200.ms());
    let reflected = s.illusion(foe, 0);
    s.observe(reflected).alive.assert_true();
    s.observe(reflected).debuff_immune.assert_true();
    s.observe(reflected).move_speed.assert_ratio(
        725,
        2,
        "Reflected Dark Portrait MS 290 * 1.25 = 362.5",
    );
}

#[test]
fn dark_portrait_attack_does_not_apply_ink_trail() {
    // Control: Dark Portrait spawns alive & debuff immune, and its attack damages victim.
    // On live Dota 7029, Dark Portrait's basic attack does NOT apply Ink Trail (false),
    // consistent with Grimstroke's own basic attack.
    let (mut s, [grim, foe, victim]) = TestServer::arena([
        Seat::rad(HeroId::GRIMSTROKE)
            .level(18)
            .scepter()
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::GRIMSTROKE)
            .east(350)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(550)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(grim).cast_on(Ab::DARK_PORTRAIT, foe).until_cast();
    s.advance(150.ms());
    let ill = s.illusion(grim, 0);
    s.unit(ill).hold();
    s.observe(ill).debuff_immune.assert_true();
    s.unit(ill).attack(victim).until_hit_on(victim);
    s.unit(ill).stop();
    s.advance(150.ms());
    s.observe(victim)
        .has_effect(Ef::INK_TRAIL_DEBUFF)
        .assert_false();
}

#[test]
fn soulbind_bkb_pierce_linkens_undispellable_lotus_and_dagon_duplication() {
    // Without L15 talent: R3 Soulbind pierces BKB, blocked by Linken's, undispellable,
    // duplicates Dagon 1 onto bound partner, and Lotus on secondary reflects back onto Grimstroke!
    let (mut s, [grim, foe_a, foe_b, foe_link]) = TestServer::arena([
        Seat::rad(HeroId::GRIMSTROKE)
            .level(18)
            .learn(Ab::SOULBIND, 3)
            .item(ItemId::DAGON),
        Seat::dire(HeroId::LION)
            .east(350)
            .item("item_black_king_bar")
            .item(ItemId::HEART),
        Seat::dire(HeroId::LION)
            .east(500)
            .item(ItemId::LOTUS_ORB)
            .item(ItemId::HEART),
        Seat::dire(HeroId::LION)
            .offset(350, 220)
            .item(ItemId::LINKENS_SPHERE),
    ])
    .passive()
    .build();

    // 1. Linken's blocks Soulbind.
    s.hero(grim).cast_on(Ab::SOULBIND, foe_link).until_cast();
    s.advance(150.ms());
    s.observe(foe_link).has_effect(Ef::SOULBIND).assert_false();

    // 2. Soulbind pierces BKB on foe_a and latches onto foe_b (within 600u).
    s.hero(grim).refresh();
    s.hero(foe_a).use_item("item_black_king_bar").until_cast();
    s.hero(grim)
        .cast_on(Ab::SOULBIND, foe_a)
        .until_effect(foe_a, Ef::SOULBIND);
    s.advance(100.ms());
    s.observe(foe_b).has_effect(Ef::SOULBIND).assert_true();
    s.observe(grim)
        .ability(Ab::SOULBIND)
        .cooldown
        .assert_in(Interval::data("R3 Soulbind 60s CD", 58.s()..=60.s()));

    // 3. Undispellable (strong dispel does not remove Soulbind).
    s.strong_dispel_debuffs(foe_b);
    s.advance(100.ms());
    s.observe(foe_b).has_effect(Ef::SOULBIND).assert_true();

    // 4. Dagon 1 on BKB foe_a (400 * 0.2905 = 116) duplicates onto foe_b (400 * 0.72625 = 290)
    // and Lotus on foe_b reflects Dagon back onto Grimstroke!
    s.hero(foe_b)
        .use_item_on(ItemId::LOTUS_ORB, foe_b)
        .until_cast();
    let m_dag = s.checkpoint();
    s.hero(grim).use_item_on(ItemId::DAGON, foe_a).until_cast();
    s.advance(150.ms());
    s.observe_damage_since(m_dag, foe_a)
        .by_item(ItemId::DAGON)
        .assert_in(Interval::data(
            "Primary Dagon 1 on BKB Lion without L15 talent (400 * 0.2905)",
            112..=120,
        ));
    s.observe_damage_since(m_dag, foe_b)
        .by_item(ItemId::DAGON)
        .assert_in(Interval::data(
            "Duplicated Dagon 1 on Lion without L15 talent (400 * 0.72625)",
            286..=295,
        ));
    s.observe_damage_since(m_dag, grim)
        .by_item(ItemId::DAGON)
        .assert_in(Interval::data(
            "Lotus on secondary reflects Dagon back onto Grimstroke",
            248..=265,
        ));
}

#[test]
fn soulbind_l15_talent_amplifies_both_primary_and_duplicated_spell_damage() {
    // Grimstroke starts with L15R (TalentSlot::of::<3>(): +25% Soulbind Spell Damage).
    // Control 1 (same trigger, unbound): Dagon 1 on unbound foe_a deals 291 in both engines.
    // Control 2 (positive talent proof): after Soulbind, duplicated Dagon 1 on foe_b deals 364 (+25%) in both engines.
    // Live Dota 7029 ALSO deals 364 (+25%) to primary foe_a.
    let (mut s, [grim, foe_a, foe_b]) = TestServer::arena([
        Seat::rad(HeroId::GRIMSTROKE)
            .level(18)
            .learn(Ab::SOULBIND, 3)
            .talent(TalentSlot::of::<3>())
            .item(ItemId::DAGON),
        Seat::dire(HeroId::LION)
            .east(350)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
        Seat::dire(HeroId::LION)
            .east(500)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // Control 1: unbound Dagon 1 on foe_a deals ~291 (no Soulbind).
    let m0 = s.checkpoint();
    s.hero(grim).use_item_on(ItemId::DAGON, foe_a).until_cast();
    s.advance(150.ms());
    s.observe_damage_since(m0, foe_a)
        .by_item(ItemId::DAGON)
        .assert_in(Interval::data(
            "Control: unbound Dagon 1 on foe_a (400 * 0.72625)",
            286..=295,
        ));

    // Cast Soulbind on foe_a (binds foe_b), refresh Dagon, cast Dagon 1 on foe_a -> BOTH take ~364!
    s.hero(grim).refresh();
    s.hero(grim)
        .cast_on(Ab::SOULBIND, foe_a)
        .until_effect(foe_b, Ef::SOULBIND);
    let m1 = s.checkpoint();
    s.hero(grim).use_item_on(ItemId::DAGON, foe_a).until_cast();
    s.advance(150.ms());
    s.observe_damage_since(m1, foe_b)
        .by_item(ItemId::DAGON)
        .assert_in(Interval::data(
            "Control: L15R +25% amplifies duplicated Dagon on secondary partner (~364)",
            358..=369,
        ));
    s.observe_damage_since(m1, foe_a)
        .by_item(ItemId::DAGON)
        .assert_in(Interval::data(
            "L15R +25% also amplifies primary Dagon on Soulbound target (~364)",
            358..=369,
        ));
}

#[test]
fn soulbind_applies_modifier_to_solo_enemy_hero_without_partner() {
    // Control: when foe_near is within 600u of foe_a, both receive modifier_grimstroke_soul_chain.
    // Solo cast: when foe_far is 650u away (> 600u bare latch), live Dota 7029 STILL applies
    // modifier_grimstroke_soul_chain to foe_solo (waiting to bind).
    let (mut s, [grim, foe_a, foe_near, foe_solo]) = TestServer::arena([
        Seat::rad(HeroId::GRIMSTROKE)
            .level(6)
            .learn(Ab::SOULBIND, 1),
        Seat::dire(HeroId::LION).east(300),
        Seat::dire(HeroId::LION).offset(300, 200),
        Seat::dire(HeroId::LION).east(1050), // 750u from foe_a & foe_near
    ])
    .passive()
    .build();

    // Control: paired Soulbind applies modifier to foe_a and foe_near.
    s.hero(grim)
        .cast_on(Ab::SOULBIND, foe_a)
        .until_effect(foe_near, Ef::SOULBIND);
    s.observe(foe_a).has_effect(Ef::SOULBIND).assert_true();

    // Solo cast on foe_solo (no ally within 600u): live Dota 7029 applies Soulbind modifier to foe_solo!
    s.hero(grim).refresh();
    s.hero(grim).at(arena_east(650)).hold();
    s.hero(grim).cast_on(Ab::SOULBIND, foe_solo).until_cast();
    s.advance(150.ms());
    s.observe(foe_solo).has_effect(Ef::SOULBIND).assert_true();
}

#[test]
fn soulbind_gleipnir_widens_latch_radius_600_to_675() {
    // R1 Soulbind (6s): bare 600u latch misses foe_b at 650u; after R1 expires (6.5s),
    // equipping Gleipnir (+75 AoE -> 675u latch) latches foe_b at 650u!
    let (mut s, [grim, foe_a, foe_b]) = TestServer::arena([
        Seat::rad(HeroId::GRIMSTROKE)
            .level(6)
            .learn(Ab::SOULBIND, 1),
        Seat::dire(HeroId::LION).east(250),
        Seat::dire(HeroId::LION).east(900), // 650u from foe_a
    ])
    .passive()
    .build();

    s.hero(grim).cast_on(Ab::SOULBIND, foe_a).until_cast();
    s.advance(150.ms());
    s.observe(foe_b).has_effect(Ef::SOULBIND).assert_false();

    // Wait for bare R1 Soulbind (6.0s) to expire before testing Gleipnir cast!
    s.advance(6.5.s());
    s.hero(grim).item("item_gungir").refresh();
    s.hero(grim)
        .cast_on(Ab::SOULBIND, foe_a)
        .until_effect(foe_b, Ef::SOULBIND);
    s.observe(foe_b).has_effect(Ef::SOULBIND).assert_true();
}

#[test]
fn soulbind_duplicates_items_past_cast_range_and_rebinds_on_death() {
    let (mut s, [grim, first, second, third]) = TestServer::arena([
        Seat::rad(HeroId::GRIMSTROKE)
            .level(18)
            .learn(Ab::SOULBIND, 3)
            .item(ItemId::CYCLONE),
        Seat::dire(HeroId::LION).east(500),
        Seat::dire(HeroId::LION).east(950),
        Seat::dire(HeroId::LION).east(1300),
    ])
    .passive()
    .build();

    s.hero(grim)
        .cast_on(Ab::SOULBIND, first)
        .until_effect(second, Ef::SOULBIND);
    // Cyclone cast range is 550; second is 950u away, yet Soulbind duplicates Cyclone onto second!
    s.hero(grim)
        .use_item_on(ItemId::CYCLONE, first)
        .until_effect(first, Ef::CYCLONE);
    s.observe(second).has_effect(Ef::CYCLONE).assert_true();

    // Kill second after Cyclone ends -> Soulbind rebinds to third when third moves within 500u!
    s.advance(2.8.s());
    s.hero(second).suicide();
    s.wait_death(second);
    s.hero(third).at(arena_east(750)).hold();
    s.wait_effect(third, Ef::SOULBIND);
    s.observe(third).has_effect(Ef::SOULBIND).assert_true();
}

#[test]
fn soulbind_status_resistance_and_leash_duration() {
    // Status Resistance (Sange & Yasha 20% SR) shortens R1 Soulbind (6.0s -> 4.8s)!
    let (mut s, [grim, sven, axe]) = TestServer::arena([
        Seat::rad(HeroId::GRIMSTROKE)
            .level(6)
            .learn(Ab::SOULBIND, 1),
        Seat::dire(HeroId::SVEN)
            .east(400)
            .item(ItemId::SANGE_AND_YASHA),
        Seat::dire(HeroId::AXE).offset(400, 250),
    ])
    .passive()
    .build();

    s.hero(grim)
        .cast_on(Ab::SOULBIND, sven)
        .until_effect(axe, Ef::SOULBIND);
    s.advance(4.6.s());
    s.observe(sven).has_effect(Ef::SOULBIND).assert_true();
    s.observe(axe).has_effect(Ef::SOULBIND).assert_true();
    s.advance(600.ms()); // 5.2s: past 4.8s (20% SR) -> gone on both!
    s.observe(sven).has_effect(Ef::SOULBIND).assert_false();
    s.observe(axe).has_effect(Ef::SOULBIND).assert_false();
}

#[test]
fn soulbind_duplicates_channeled_fiends_grip_and_flaming_lasso() {
    let (mut s, [grim, bane, bat, v1, v2]) = TestServer::arena([
        Seat::rad(HeroId::GRIMSTROKE)
            .level(18)
            .learn(Ab::SOULBIND, 3),
        Seat::rad(HeroId::BANE)
            .east(100)
            .level(6)
            .learn(Ab::FIENDS_GRIP, 1),
        Seat::rad(HeroId::BATRIDER)
            .offset(100, 150)
            .level(6)
            .learn(Ab::FLAMING_LASSO, 1),
        Seat::dire(HeroId::LION).east(350).item(ItemId::HEART),
        Seat::dire(HeroId::LION).east(500).item(ItemId::HEART),
    ])
    .passive()
    .build();

    s.hero(grim)
        .cast_on(Ab::SOULBIND, v1)
        .until_effect(v2, Ef::SOULBIND);

    let m = s.checkpoint();
    s.hero(bane).cast_on(Ab::FIENDS_GRIP, v1).until_cast();
    s.advance(1.2.s());
    s.observe(v1).has_effect(Ef::BANE_FIENDS_GRIP).assert_true();
    s.observe(v2).has_effect(Ef::BANE_FIENDS_GRIP).assert_true();
    s.observe_damage_since(m, v1)
        .by_ability(Ab::FIENDS_GRIP)
        .assert_in(Interval::data("Fiend's Grip damages v1", 30..=150));
    s.observe_damage_since(m, v2)
        .by_ability(Ab::FIENDS_GRIP)
        .assert_in(Interval::data(
            "Soulbound Fiend's Grip damages v2",
            30..=150,
        ));

    s.hero(bane).stop();
    s.hero(bat)
        .cast_on(Ab::FLAMING_LASSO, v1)
        .until_effect(v1, Ef::FLAMING_LASSO);
    s.observe(v2).has_effect(Ef::FLAMING_LASSO).assert_true();
}

#[test]
fn soulbind_leash_prevents_tp_scroll() {
    let (mut s, [grim, v1, v2]) = TestServer::arena([
        Seat::rad(HeroId::GRIMSTROKE)
            .level(18)
            .learn(Ab::SOULBIND, 3),
        Seat::dire(HeroId::LION)
            .east(350)
            .item(ItemId::TOWN_PORTAL_SCROLL),
        Seat::dire(HeroId::LION).east(500),
    ])
    .passive()
    .build();

    let dire_fountain = s.fountain_pos(Team::Dire);
    s.hero(grim)
        .cast_on(Ab::SOULBIND, v1)
        .until_effect(v2, Ef::SOULBIND);
    s.hero(v1)
        .refresh_hero(true, false)
        .try_use_item_on(ItemId::TOWN_PORTAL_SCROLL, dire_fountain)
        .allow_rejected();
    // Live Dota 7029 rejects the order at b15 but accepts it at b1; either way the TP never starts:
    // no cooldown, and v1 is still leashed in place after the 3s channel would have finished.
    s.advance(500.ms());
    s.observe(v1)
        .item(ItemId::TOWN_PORTAL_SCROLL)
        .cooldown
        .assert_eq(0.s());
    s.advance(3.5.s());
    s.observe(v1).has_effect(Ef::SOULBIND).assert_true();
    s.observe(v1).pos.assert_within(
        arena_east(350),
        Interval::data("Soulbound hero cannot TP while leashed", fx(0)..=fx(50)),
    );
    s.observe(v1)
        .item(ItemId::TOWN_PORTAL_SCROLL)
        .cooldown
        .assert_eq(0.s());
}

#[test]
fn soulbind_leash_clamps_walking_without_dragging_stationary_partner() {
    // Control: both heroes start at 300u and 600u and gain modifier_grimstroke_soul_chain.
    // Walking v2 east for 2.5s while v1 stays stationary at 300u:
    // live Dota 7029 stops v2 at ~905u (dist 5u from arena_east(900)) and leaves v1 at 300u.
    let (mut s, [grim, v1, v2]) = TestServer::arena([
        Seat::rad(HeroId::GRIMSTROKE)
            .level(18)
            .learn(Ab::SOULBIND, 3)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION).east(300).held().no_auto_attack(),
        Seat::dire(HeroId::LION).east(600).no_auto_attack(),
    ])
    .build();

    s.hero(grim)
        .cast_on(Ab::SOULBIND, v1)
        .until_effect(v2, Ef::SOULBIND);
    s.observe(v1).pos.assert_within(
        arena_east(300),
        Interval::data("Control: v1 starts at arena_east(300)", fx(0)..=fx(5)),
    );
    s.hero(v2).move_to(arena_east(1350));
    s.advance(2.5.s());
    s.observe(v2).has_effect(Ef::SOULBIND).assert_true();
    s.observe(v1).pos.assert_within(
        arena_east(300),
        Interval::data(
            "Stationary v1 is not dragged east by v2 walking",
            fx(0)..=fx(30),
        ),
    );
    s.observe(v2).pos.assert_within(
        arena_east(900),
        Interval::data(
            "Soulbind leash stops walking v2 at ~600u of v1 (live dist=5u)",
            fx(0)..=fx(80),
        ),
    );
}

#[test]
fn soulbind_does_not_apply_ink_trail() {
    // Formerly an expect_dota_bug against the tooltip ("attacks and spells"). Live Dota 7029 is self-consistent:
    // Ink Trail comes only from Grimstroke's damaging abilities, never from his basic attacks, Dark Portrait
    // attacks, his own Dagon or the non-damaging Soulbind, so live wins.
    let (mut s, [grim, foe_a, foe_b]) = TestServer::arena([
        Seat::rad(HeroId::GRIMSTROKE)
            .level(18)
            .learn(Ab::SOULBIND, 3)
            .learn(Ab::PHANTOMS_EMBRACE, 4),
        Seat::dire(HeroId::LION).east(350).item(ItemId::HEART),
        Seat::dire(HeroId::LION).east(500).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(grim)
        .cast_on(Ab::SOULBIND, foe_a)
        .until_effect(foe_b, Ef::SOULBIND);
    s.observe(foe_a)
        .has_effect(Ef::INK_TRAIL_DEBUFF)
        .assert_false();
    s.observe(foe_b)
        .has_effect(Ef::INK_TRAIL_DEBUFF)
        .assert_false();

    // Control: Phantom's Embrace (a damaging Grimstroke ability) applies Ink Trail.
    s.hero(grim)
        .cast_on(Ab::PHANTOMS_EMBRACE, foe_a)
        .until_effect(foe_a, Ef::PHANTOMS_EMBRACE_DEBUFF);
    s.advance(300.ms());
    s.observe(foe_a)
        .has_effect(Ef::INK_TRAIL_DEBUFF)
        .assert_true();
}

#[test]
fn soulbind_takes_the_speed_of_two_who_pull_apart_at_the_end_of_the_leash() {
    // At `chain_break_distance` the pair is held by its movement speed, which falls to nearly nothing,
    // not by a wall: what the client shows and what slows and hastes work on is that speed.
    let (mut s, [grim, foe, other]) = TestServer::arena([
        Seat::rad(HeroId::GRIMSTROKE)
            .level(18)
            .learn(Ab::SOULBIND, 3)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE).east(500).no_auto_attack(),
        Seat::dire(HeroId::SVEN).east(800).no_auto_attack(),
    ])
    .build();
    s.hero(grim)
        .cast_on(Ab::SOULBIND, foe)
        .until_effect(other, Ef::SOULBIND);
    s.observe(foe).move_speed.assert_eq(fx(280));
    s.hero(foe).move_to(offset(arena_east(500), 0, 1500));
    s.hero(other).move_to(offset(arena_east(800), 0, -1500));
    s.advance(3.s());
    // Control: still bound, and held.
    s.observe(foe).has_effect(Ef::SOULBIND).assert_true();
    s.observe(foe).move_speed.assert_in(Interval::data(
        "held by the leash: 0.12 units a second",
        fx(0)..=fx(1),
    ));
}

#[test]
fn ink_swell_explodes_and_stuns_when_basic_dispelled_early() {
    // Live Dota 7029: basic-dispelling Ink Swell early immediately detonates it (dealing accumulated
    // burst damage and stunning nearby enemies).
    let (mut s, [grim, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::GRIMSTROKE)
            .level(10)
            .learn(Ab::INK_SWELL, 4)
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::SVEN)
            .east(200)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(350)
            .item("item_nullifier")
            .items([ItemId::HEART; 2])
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.advance(100.ms());

    let m_pre = s.checkpoint();
    s.hero(grim)
        .cast_on(Ab::INK_SWELL, ally)
        .until_effect(ally, Ef::INK_SWELL_BUFF);
    s.advance(1.3.s());
    // Control: tendrils have damaged foe, and foe is not yet stunned.
    s.observe_damage_since(m_pre, foe)
        .by_ability(Ab::INK_SWELL)
        .assert_in(Interval::data(
            "Control: ~6 tendril ticks before dispel",
            50..=85,
        ));
    s.observe(foe).stunned.assert_false();

    // Enemy basic-dispels Ink Swell from ally early via Nullifier -> immediate explosion stuns foe!
    let m_disp = s.checkpoint();
    s.hero(foe).use_item_on("item_nullifier", ally).until_cast();
    s.advance(250.ms());
    s.observe(ally)
        .has_effect(Ef::INK_SWELL_BUFF)
        .assert_false();
    s.observe(foe).stunned.assert_true();
    s.observe_damage_since(m_disp, foe)
        .by_ability(Ab::INK_SWELL)
        .assert_in(Interval::data(
            "Early-dispel Ink Swell explosion burst",
            70..=165,
        ));
}

#[test]
fn soulbind_primary_keeps_its_debuff_when_secondary_dies() {
    // Live Dota 7029: when the secondary Soulbind target dies with no third hero in latch range,
    // the surviving primary keeps `modifier_grimstroke_soul_chain` for its remaining duration.
    let (mut s, [grim, primary, secondary]) = TestServer::arena([
        Seat::rad(HeroId::GRIMSTROKE)
            .level(18)
            .learn(Ab::SOULBIND, 3)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(350)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION).east(500).held().no_auto_attack(),
    ])
    .build();
    s.advance(100.ms());

    s.hero(grim)
        .cast_on(Ab::SOULBIND, primary)
        .until_effect(secondary, Ef::SOULBIND);
    // Control: both primary and secondary are soulbound.
    s.observe(primary).has_effect(Ef::SOULBIND).assert_true();
    s.observe(secondary).has_effect(Ef::SOULBIND).assert_true();

    // Kill secondary -> primary keeps Soulbind!
    s.hero(grim)
        .hit(secondary, 5000, dotaoss_proto::DamageKind::Pure);
    s.advance(200.ms());
    s.observe(secondary).alive.assert_false();
    s.observe(primary).has_effect(Ef::SOULBIND).assert_true();
}

#[test]
fn soulbind_l15_talent_amplifies_aoe_stroke_of_fate() {
    // L15R talent (`+25% Soulbind Spell Damage`): live Dota 7029 amplifies even non-duplicated
    // AoE spells (Stroke of Fate) on a soulbound target by +25% (190 -> 238).
    let (mut s, [grim, foe_a, foe_b]) = TestServer::arena([
        Seat::rad(HeroId::GRIMSTROKE)
            .level(18)
            .learn(Ab::STROKE_OF_FATE, 4)
            .learn(Ab::SOULBIND, 3)
            .talent(TalentSlot::of::<3>()) // L15R +25% Soulbind Spell Damage
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .east(350)
            .items([ItemId::HEART; 2])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .offset(350, 400)
            .items([ItemId::HEART; 2])
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.advance(100.ms());

    // Control: unbound Stroke of Fate R4 (260 raw * 0.73 = 190 on L1 Pudge).
    let m0 = s.checkpoint();
    s.hero(grim)
        .cast_on(Ab::STROKE_OF_FATE, arena_east(350))
        .until_cast();
    s.advance(500.ms());
    s.observe_damage_since(m0, foe_a)
        .by_ability(Ab::STROKE_OF_FATE)
        .assert_in(Interval::data(
            "Control: unbound Stroke R4 on Pudge (~190)",
            186..=194,
        ));

    // Bind foe_a to foe_b, refresh, cast Stroke of Fate R4 ONLY hitting foe_a -> amplified +25% (238)!
    s.hero(grim).refresh_hero(true, true);
    s.hero(grim)
        .cast_on(Ab::SOULBIND, foe_a)
        .until_effect(foe_b, Ef::SOULBIND);
    let m1 = s.checkpoint();
    s.hero(grim)
        .cast_on(Ab::STROKE_OF_FATE, arena_east(350))
        .until_cast();
    s.advance(500.ms());
    s.observe_damage_since(m1, foe_a)
        .by_ability(Ab::STROKE_OF_FATE)
        .assert_in(Interval::data(
            "Stroke of Fate on Soulbound foe with L15R (+25% = 238)",
            234..=242,
        ));
}

#[test]
fn ink_swell_explosion_stuns_the_enemy_whose_aeon_disk_it_sets_off() {
    // Live Dota 7029: Ink Swell burst damage sets off Aeon Disk (strong dispel) BEFORE the stun
    // is applied, so the target stays stunned while Aeon Disk is active.
    let (mut s, [grim, foe]) = TestServer::arena([
        Seat::rad(HeroId::GRIMSTROKE)
            .level(10)
            .learn(Ab::INK_SWELL, 4)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::SVEN)
            .east(200)
            .level(20)
            .item("item_aeon_disk")
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.advance(6.5.s());
    s.set_hp(foe, 1760);
    s.hero(grim)
        .cast_on(Ab::INK_SWELL, grim)
        .until_effect(grim, Ef::INK_SWELL_BUFF);
    s.advance(3.2.s());
    // Control: Aeon Disk procced from the explosion.
    s.observe(foe).has_effect(Ef::AEON_DISK_BUFF).assert_true();
    // Stun applied after Aeon Disk strong dispel.
    s.observe(foe).stunned.assert_true();
}

/// Live 7029: Gleipnir (+60 AoE) widens Soulbind's leash clamp (595u -> 655u, `grimstroke.rs:548`)
/// AND its break/re-latch distance (`600 * 1.3 = 780u` -> `660 * 1.3 = 858u`, `grimstroke.rs:1083`).
#[test]
fn grimstroke_soulbind_leash_radius_widens_with_aoe_bonus() {
    let (mut s, [grim, primary, secondary]) = TestServer::arena([
        Seat::rad(HeroId::GRIMSTROKE)
            .level(18)
            .learn(Ab::SOULBIND, 3)
            .item("item_gungir"),
        Seat::dire(HeroId::SVEN).east(350).item(ItemId::HEART),
        Seat::dire(HeroId::AXE)
            .east(550)
            .item("item_boots")
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // 1. Walk clamp (`grimstroke.rs:548`): with Gleipnir (+60 AoE), secondary walks past bare 595u
    //    clamp to ~655u away from primary (`east(350)` -> `east(1005)`).
    s.hero(grim)
        .cast_on(Ab::SOULBIND, primary)
        .until_effect(secondary, Ef::SOULBIND);
    s.hero(secondary).move_to(arena_east(1500));
    s.advance(3.s());
    s.observe(secondary).has_effect(Ef::SOULBIND).assert_true();
    s.observe(secondary)
        .pos
        .assert_outside(arena_east(350), fx(625));

    // 2. Break distance (`grimstroke.rs:1083`): bare `max_gap = 600 * 1.3 = 780u` snaps at 820u,
    //    whereas Gleipnir-widened `max_gap = 660 * 1.3 = 858u` keeps Soulbind intact at 820u!
    s.hero(secondary).at(arena_east(350 + 820)).hold();
    s.advance(200.ms());
    s.observe(secondary).has_effect(Ef::SOULBIND).assert_true();
}

fn arena<const N: usize>(seats: [Seat; N]) -> (TestServer, [SeatHandle; N]) {
    TestServer::arena(seats).passive().build()
}

/// Live: Meat Hook dealt the portrait 990 and dragged it along, and Mystic Flare burned it, where
/// either destroys a common illusion. "Illusion is now a Strong Illusion".
#[test]
#[ignore = "pv3 RED: Dark Portrait is no strong illusion"]
fn dark_portrait_survives_a_meat_hook() {
    let (portrait, hook) = (
        ab_key("grimstroke_dark_portrait"),
        ab_key("pudge_meat_hook"),
    );
    let (mut s, [grimstroke, axe, pudge]) = arena([
        Seat::rad(HeroId::GRIMSTROKE)
            .offset(0, 300)
            .level(25)
            .scepter(),
        Seat::dire(HeroId::AXE)
            .east(400)
            .level(25)
            .item("item_heart"),
        Seat::dire(HeroId::PUDGE)
            .offset(900, 300)
            .level(25)
            .learn(hook, 4),
    ]);
    s.hero(grimstroke).cast_on(portrait, axe).until_cast();
    s.advance(300.ms());
    let illusion = s.illusions_of(grimstroke)[0];
    s.hero(axe).at(arena_offset(0, 3000));
    s.unit(illusion).at(arena_offset(500, 300)).hold();
    s.advance(66.ms());
    s.hero(pudge)
        .cast_on(hook, arena_offset(500, 300))
        .until_cast();
    s.advance(1.s());
    s.observe(illusion).alive.assert_true();
}

/// Ink Swell charges its burst and stun by the time it has a hero in reach, and an illusion is no
/// hero to it: beside Pudge's Manta image alone the tendrils go on, and the buff ends without a
/// burst. Dota: the image is at full health and free to act after the buff has run out.
#[test]
#[ignore = "pv3 RED: an enemy illusion charges the burst and the stun of Ink Swell"]
fn ink_swell_is_not_charged_by_an_enemy_illusion() {
    let (mut s, [grim, foe]) = duel(
        Seat::rad(HeroId::GRIMSTROKE)
            .level(10)
            .learn(Ab::INK_SWELL, 4),
        dire(HeroId::PUDGE, 350).items([ItemId::HEART, ItemId::HEART, ItemId::MANTA]),
    );
    s.hero(foe).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let (image, spare) = (s.illusion(foe, 0), s.illusion(foe, 1));
    s.hero(foe).at(arena_east(1600)).hold();
    s.unit(spare).at(arena_east(1500)).hold();
    s.unit(image).at(arena_east(200)).hold();
    s.advance(100.ms());

    let cast = s.checkpoint();
    s.hero(grim)
        .cast_on(Ab::INK_SWELL, grim)
        .until_effect(grim, Ef::INK_SWELL_BUFF);
    s.advance(2.s());
    // Control: the tendrils do reach the image.
    s.observe_damage_since(cast, image)
        .by_ability(Ab::INK_SWELL)
        .assert_gt(0);
    s.advance(1250.ms());
    s.observe(grim)
        .has_effect(Ef::INK_SWELL_BUFF)
        .assert_false();
    s.observe(image).stunned.assert_false();
}

/// A Dark Portrait is an illusion of Grimstroke's own, and its attacks lay Ink Trail as well.
#[test]
#[ignore = "pv3 RED: an attack of a Dark Portrait lays no Ink Trail"]
fn ink_trail_is_laid_by_an_attack_of_a_dark_portrait() {
    let (mut s, [grimstroke, drawn, foe]) = TestServer::arena([
        Seat::rad(HeroId::GRIMSTROKE).level(18).scepter(),
        dire(HeroId::GRIMSTROKE, 350).item(ItemId::HEART),
        dire(HeroId::LION, 650).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(grimstroke)
        .cast_on(Ab::DARK_PORTRAIT, drawn)
        .until_cast();
    s.advance(200.ms());
    let portrait = s.illusion(grimstroke, 0);
    s.unit(portrait).attack(foe).until_hit_on_within(foe, 5.s());
    s.unit(portrait).stop();
    s.advance(100.ms());
    s.observe(foe)
        .has_effect(Ef::INK_TRAIL_DEBUFF)
        .assert_true();
}

/// Dagon sent back by Lotus Orb strikes both heroes Soulbind holds, as it does when it is cast at
/// one of them.
#[test]
#[ignore = "pv3 RED: an item reflected at a soulbound hero does not reach the other"]
fn a_reflected_dagon_strikes_both_soulbound_heroes() {
    let (mut s, [grimstroke, warded, caster, bound]) = TestServer::arena([
        Seat::rad(HeroId::GRIMSTROKE)
            .level(18)
            .learn(Ab::SOULBIND, 3),
        Seat::rad(HeroId::SVEN)
            .offset(0, 250)
            .level(18)
            .item(ItemId::LOTUS_ORB),
        dire(HeroId::LION, 400)
            .level(18)
            .items([ItemId::DAGON, ItemId::HEART]),
        dire(HeroId::PUDGE, 550).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(grimstroke)
        .cast_on(Ab::SOULBIND, caster)
        .until_effect(caster, Ef::SOULBIND);
    s.advance(200.ms());
    s.observe(bound).has_effect(Ef::SOULBIND).assert_true();
    s.hero(warded)
        .use_item_on(ItemId::LOTUS_ORB, warded)
        .until_cast();
    let cast = s.checkpoint();
    s.hero(caster)
        .use_item_on(ItemId::DAGON, warded)
        .until_cast();
    s.advance(300.ms());
    // Control: the Dagon came back to its caster.
    s.observe_damage_since(cast, caster)
        .by_item(ItemId::DAGON)
        .assert_gt(0);
    s.observe_damage_since(cast, bound)
        .by_item(ItemId::DAGON)
        .assert_gt(0);
}

const SHADOW_BLADE: &str = "item_invis_sword";

/// Soulbind gives sight of both heroes it holds, an invisible one too.
#[test]
#[ignore = "pv3 RED: a hero Soulbind holds cannot be seen while invisible"]
fn soulbind_shows_an_invisible_hero_it_holds() {
    let (mut s, [grimstroke, foe, bound]) = night_arena([
        Seat::rad(HeroId::GRIMSTROKE)
            .level(18)
            .learn(Ab::SOULBIND, 1),
        dire(HeroId::LION, 600).level(18),
        dire(HeroId::SVEN, 750).level(18).item(SHADOW_BLADE),
    ]);
    s.hero(grimstroke).cast_on(Ab::SOULBIND, foe).until_cast();
    s.advance(200.ms());
    s.observe(bound).has_effect(Ef::SOULBIND).assert_true();
    s.hero(bound).use_item(SHADOW_BLADE).until_cast();
    s.advance(800.ms());
    s.observe_visible(grimstroke, bound).assert_true();
}

fn druid(east: i32) -> Seat {
    dire(HeroId::LONE_DRUID, east).level(18)
}

/// A Spirit Bear is a hero: tendrils that reached him charge the burst and the stun of Ink Swell.
#[test]
#[ignore = "pv3 RED: a Spirit Bear does not charge the burst and the stun of Ink Swell"]
fn ink_swell_is_charged_by_a_spirit_bear() {
    let (mut s, [grimstroke, druid]) = duel(
        Seat::rad(HeroId::GRIMSTROKE)
            .level(18)
            .learn(Ab::INK_SWELL, 4),
        druid(1400),
    );
    let bear = idle_spirit_bear_at(&mut s, druid, arena_east(200));
    s.hero(grimstroke)
        .cast_on(Ab::INK_SWELL, grimstroke)
        .until_cast();
    s.hero(grimstroke).disarm_self(9.s());
    s.advance(3300.ms());
    s.observe(bear).stunned.assert_true();
}

/// Soulbind binds its target to a Spirit Bear nearby: he is an allied hero.
#[test]
#[ignore = "pv3 RED: Soulbind does not take a Spirit Bear for the second hero"]
fn soulbind_binds_a_hero_to_a_spirit_bear() {
    let (mut s, [grimstroke, druid]) = duel(
        Seat::rad(HeroId::GRIMSTROKE)
            .level(18)
            .learn(Ab::SOULBIND, 1),
        druid(1600),
    );
    let bear = idle_spirit_bear_at(&mut s, druid, arena_east(400));
    s.hero(druid).at(arena_east(600)).hold();
    s.hero(grimstroke)
        .cast_on(Ab::SOULBIND, druid)
        .until_effect(druid, Ef::SOULBIND);
    s.advance(200.ms());
    s.observe(bear).has_effect(Ef::SOULBIND).assert_true();
}

/// Soulbind can be cast on a Spirit Bear, and binds him to his druid.
#[test]
#[ignore = "pv3 RED: Soulbind cannot be cast on a Spirit Bear"]
fn soulbind_can_be_cast_on_a_spirit_bear() {
    let (mut s, [grimstroke, druid]) = duel(
        Seat::rad(HeroId::GRIMSTROKE)
            .level(18)
            .learn(Ab::SOULBIND, 1),
        druid(1600),
    );
    let bear = idle_spirit_bear_at(&mut s, druid, arena_east(400));
    s.hero(druid).at(arena_east(600)).hold();
    s.hero(grimstroke)
        .try_cast_on(Ab::SOULBIND, bear)
        .allow_rejected();
    s.advance(1.s());
    s.observe(bear).has_effect(Ef::SOULBIND).assert_true();
}

/// Dark Portrait can be cast on a Spirit Bear: it is spent on him, and leaves an image of him.
#[test]
#[ignore = "pv3 RED: Dark Portrait cannot be cast on a Spirit Bear"]
fn dark_portrait_can_be_cast_on_a_spirit_bear() {
    let (mut s, [grimstroke, druid]) = duel(
        Seat::rad(HeroId::GRIMSTROKE).level(18).scepter(),
        druid(1600),
    );
    let bear = idle_spirit_bear_at(&mut s, druid, arena_east(400));
    s.hero(grimstroke)
        .try_cast_on(Ab::DARK_PORTRAIT, bear)
        .allow_rejected();
    s.advance(1.s());
    s.observe(grimstroke)
        .ability(Ab::DARK_PORTRAIT)
        .cooldown
        .assert_gt(30.s());
}

fn portrait_of_a_wounded_axe() -> (TestServer, [SeatHandle; 2], UnitHandle) {
    let (mut s, [grimstroke, foe]) = TestServer::arena([
        Seat::rad(HeroId::GRIMSTROKE).level(20).scepter().held(),
        Seat::dire(HeroId::AXE).east(400).level(20).passive(),
    ])
    .build();
    s.hero(grimstroke).disarm_self(30.s());
    s.hero(foe).set_vitals(Some(700), Some(120));
    s.hero(grimstroke)
        .cast_on(Ab::DARK_PORTRAIT, foe)
        .until_cast();
    let image = s.wait_spawn(grimstroke, "the portrait of Axe", |unit| {
        unit.team == Team::Radiant && unit.is_illusion && unit.hero == Some(HeroId::AXE)
    });
    (s, [grimstroke, foe], image)
}

/// Dota: 707 of health and 121 of mana on the image of an Axe with 700 and 120.
#[test]
#[ignore = "pv3 RED: a Dark Portrait comes out unhurt (live it has the health and mana of whom it shows)"]
fn dark_portrait_copies_the_health_and_mana_of_its_victim() {
    let (s, _, image) = portrait_of_a_wounded_axe();
    s.observe(image)
        .hp
        .assert_in(Interval::data("700 and its regeneration", 690..=715));
    s.observe(image)
        .mana
        .assert_in(Interval::data("120 and its regeneration", 118..=125));
}

/// Dota: a Dark Portrait is given no order. With its original gone it turns on whoever is near.
#[test]
#[ignore = "pv3 RED: a Dark Portrait runs after the hero it shows (live it takes on the nearest enemy)"]
fn dark_portrait_takes_on_the_nearest_enemy() {
    let (mut s, [_, foe], image) = portrait_of_a_wounded_axe();
    let creep = s.spawn_demo_melee_creep(foe, Team::Dire, arena_offset(400, 130));
    s.hero(foe).at(arena_offset(400, 1200)).hold();
    s.advance(2.s());
    s.observe(image).pos.assert_within(
        arena_offset(400, 130),
        Interval::data("beside the creep", fx(0)..=fx(300)),
    );
    s.observe_damage(creep).by_attack().assert_gt(0);
}
