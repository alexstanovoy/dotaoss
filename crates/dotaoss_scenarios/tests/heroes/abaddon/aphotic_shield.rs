//! Aphotic Shield (W) tests for Abaddon: all ranks, strong dispel, barrier/explosion lifecycle,
//! BKB ally/enemy, AoE + Gleipnir, L20R/L25L charges + Octarine, Kaya, and Shard reflect.

use dotaoss_proto::{
    AbilityId as Ab, ControlKind, DamageKind, EffectId as Ef, HeroId, ItemId, TalentSlot, Team,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset,
};

use super::abaddon_passive_vs;
use dotaoss_scenarios::helpers::fx;

#[test]
fn aphotic_shield_ranks_1_to_4_barrier_explosion_mana_cd_and_duration() {
    let (mut s, [a, foe]) = abaddon_passive_vs(HeroId::PUDGE, 1000, 7, &[]);

    let ranks: [(u8, i32, i32, u64); 4] = [
        // (rank, absorb, mana, cd_secs)
        (1, 120, 110, 13),
        (2, 150, 120, 11),
        (3, 180, 130, 9),
        (4, 210, 140, 7),
    ];

    // L7 Abaddon INT = 31 -> max_mana = 447.
    for (_, absorb, mana, cd_secs) in ranks {
        s.hero(a)
            .learn(Ab::APHOTIC_SHIELD, 1)
            .refresh_hero(true, true);
        let creep = s.spawn_demo_melee_creep(a, Team::Dire, arena_offset(200, 100));
        s.unit(creep).hold();

        s.hero(a)
            .cast_on(Ab::APHOTIC_SHIELD, a)
            .until_effect(a, Ef::APHOTIC_SHIELD);
        s.observe(a).mana.assert_in(Interval::data(
            "447 max_mana - Aphotic Shield mana cost (+ up to 0.3s regen)",
            (447 - mana)..=(447 - mana + 2),
        ));
        s.observe(a)
            .ability(Ab::APHOTIC_SHIELD)
            .cooldown
            .assert_in(Interval::data(
                "Aphotic Shield rank CD",
                (cd_secs * 1000 - 200).ms()..=(cd_secs * 1000).ms(),
            ));

        // Partial damage (absorb - 10) leaves shield intact with 0 HP lost; 20 Pure breaks & explodes for exact absorb.
        let hp0 = s.observe(a).hp;
        s.hero(foe)
            .damage_on(a, (absorb - 10) as u16, DamageKind::Pure);
        s.advance(100.ms());
        s.observe(a).has_effect(Ef::APHOTIC_SHIELD).assert_true();
        (s.observe(a).hp - hp0).assert_in(Interval::data("0 HP lost + regen", 0..=4));

        let m_exp = s.checkpoint();
        s.hero(foe).damage_on(a, 20, DamageKind::Pure);
        s.wait_effect_end(a, Ef::APHOTIC_SHIELD);
        s.advance(100.ms());
        s.observe_damage_since(m_exp, creep)
            .by_ability(Ab::APHOTIC_SHIELD)
            .assert_eq(absorb);
        s.hero(a).destroy(creep);
    }

    // Full 12.0s natural expiry timeline: present at 11.6s, expired & exploded at 12.3s.
    let creep = s.spawn_demo_melee_creep(a, Team::Dire, arena_offset(200, 100));
    s.unit(creep).hold();
    s.hero(a)
        .refresh_hero(true, true)
        .cast_on(Ab::APHOTIC_SHIELD, a)
        .until_effect(a, Ef::APHOTIC_SHIELD);
    let m_nat = s.checkpoint();
    s.advance(11.6.s());
    s.observe(a).has_effect(Ef::APHOTIC_SHIELD).assert_true();
    s.observe_damage_since(m_nat, creep)
        .by_ability(Ab::APHOTIC_SHIELD)
        .assert_eq(0);
    s.advance(700.ms());
    s.observe(a).has_effect(Ef::APHOTIC_SHIELD).assert_false();
    s.observe_damage_since(m_nat, creep)
        .by_ability(Ab::APHOTIC_SHIELD)
        .assert_eq(210);
}

#[test]
fn aphotic_shield_strong_dispel_recast_enemy_dispel_overflow_and_friendly_only() {
    let (mut s, [a, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::ABADDON)
            .level(18)
            .learn(Ab::APHOTIC_SHIELD, 4)
            .passive(),
        Seat::rad(HeroId::LION).east(150).level(10).passive(),
        Seat::dire(HeroId::PUDGE)
            .east(350)
            .level(10)
            .item("item_nullifier")
            .passive(),
    ])
    .build();

    let creep = s.spawn_demo_melee_creep(a, Team::Dire, arena_offset(200, 120));
    s.unit(creep).hold();

    // 1. Strong dispel removes stun on ally.
    s.hero(foe).stun(ally, 4.s());
    s.observe(ally).stunned.assert_true();
    s.hero(a)
        .cast_on(Ab::APHOTIC_SHIELD, ally)
        .until_effect(ally, Ef::APHOTIC_SHIELD);
    s.observe(ally).stunned.assert_false();

    // 2. Recasting on already-shielded ally explodes old shield (210) and applies fresh shield.
    s.hero(a).refresh_hero(true, true);
    let m_rec = s.checkpoint();
    s.hero(a).cast_on(Ab::APHOTIC_SHIELD, ally).until_cast();
    s.advance(100.ms());
    s.observe(ally).has_effect(Ef::APHOTIC_SHIELD).assert_true();
    s.observe_damage_since(m_rec, creep)
        .by_ability(Ab::APHOTIC_SHIELD)
        .assert_eq(210);

    // 3. Enemy basic dispel (Nullifier) removes shield and triggers 210 explosion.
    let m_disp = s.checkpoint();
    s.hero(foe).use_item_on("item_nullifier", ally).until_cast();
    s.wait_effect_end(ally, Ef::APHOTIC_SHIELD);
    s.advance(100.ms());
    s.observe_damage_since(m_disp, creep)
        .by_ability(Ab::APHOTIC_SHIELD)
        .assert_eq(210);

    // 4. Overflow damage: 500 Pure on 210 shield takes 290 HP damage and explodes for 210.
    s.set_hp(creep, 550);
    s.wait_effect_end(ally, Ef::NULLIFIER_MUTE);
    s.dispel(ally, true, false);
    s.hero(a)
        .refresh_hero(true, true)
        .cast_on(Ab::APHOTIC_SHIELD, ally)
        .until_effect(ally, Ef::APHOTIC_SHIELD);
    s.set_hp(ally, 600);
    let hp_ov = s.observe(ally).hp;
    let m_ov = s.checkpoint();
    s.hero(foe).damage_on(ally, 500, DamageKind::Pure);
    s.wait_effect_end(ally, Ef::APHOTIC_SHIELD);
    s.advance(100.ms());
    (hp_ov - s.observe(ally).hp)
        .assert_in(Interval::data("500 - 210 barrier = 290 HP lost", 287..=291));
    s.observe_damage_since(m_ov, creep)
        .by_ability(Ab::APHOTIC_SHIELD)
        .assert_eq(210);

    // 5. Friendly-only: casting on enemy Pudge is rejected (put last for SOFT export).
    s.hero(a).refresh_hero(true, true);
    s.hero(a)
        .try_cast_on(Ab::APHOTIC_SHIELD, foe)
        .expect_any_rejected();
    s.observe(foe).has_effect(Ef::APHOTIC_SHIELD).assert_false();
}

#[test]
fn aphotic_shield_bkb_enemy_and_aoe_gleipnir_boundaries() {
    // Anchor Abaddon at west(-350) so +665..+800 creeps sit cleanly in open terrain.
    let origin = arena_east(-350);
    let (mut s, [a, foe]) = TestServer::arena([
        Seat::rad(HeroId::ABADDON)
            .at(origin)
            .level(18)
            .learn(Ab::APHOTIC_SHIELD, 4)
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .at(arena_east(-50))
            .level(10)
            .item("item_black_king_bar")
            .passive(),
    ])
    .build();

    // 1. Bare explosion radius 675u (+24u creep hull = 699u): separate y lanes to prevent spawn collision:
    // c_in at (+640, +120) -> dist 651u, c_out at (+720, -120) -> dist 730u.
    let c_in = s.spawn_demo_melee_creep(a, Team::Dire, arena_offset(290, 120));
    let c_out = s.spawn_demo_melee_creep(a, Team::Dire, arena_offset(370, -120));
    s.unit(c_in).hold();
    s.unit(c_out).hold();

    // BKB'd enemy hero takes reduced Magical explosion damage.
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.observe(foe).debuff_immune.assert_true();
    s.hero(a)
        .cast_on(Ab::APHOTIC_SHIELD, a)
        .until_effect(a, Ef::APHOTIC_SHIELD);
    let m1 = s.checkpoint();
    s.hero(foe).damage_on(a, 220, DamageKind::Pure);
    s.wait_effect_end(a, Ef::APHOTIC_SHIELD);
    s.advance(100.ms());
    s.observe_damage_since(m1, c_in)
        .by_ability(Ab::APHOTIC_SHIELD)
        .assert_eq(210);
    s.observe_damage_since(m1, c_out)
        .by_ability(Ab::APHOTIC_SHIELD)
        .assert_eq(0);
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::APHOTIC_SHIELD)
        .assert_in(Interval::data(
            "210 Magical vs BKB L10 Pudge (~59..64)",
            59..=64,
        ));

    // 2. Gleipnir (+75 AoE -> 750u + 24 hull = 774u): c_out at 730u IS hit, c_far at (+800, +120 -> 809u) is NOT hit.
    s.hero(a).destroy(c_in);
    let c_far = s.spawn_demo_melee_creep(a, Team::Dire, arena_offset(450, 120));
    s.unit(c_far).hold();
    s.hero(a)
        .item("item_gungir")
        .refresh_hero(true, true)
        .cast_on(Ab::APHOTIC_SHIELD, a)
        .until_effect(a, Ef::APHOTIC_SHIELD);
    let m2 = s.checkpoint();
    s.hero(foe).damage_on(a, 220, DamageKind::Pure);
    s.wait_effect_end(a, Ef::APHOTIC_SHIELD);
    s.advance(100.ms());
    s.observe_damage_since(m2, c_out)
        .by_ability(Ab::APHOTIC_SHIELD)
        .assert_eq(210);
    s.observe_damage_since(m2, c_far)
        .by_ability(Ab::APHOTIC_SHIELD)
        .assert_eq(0);
}

#[test]
fn aphotic_shield_can_target_bkb_ally_in_742a() {
    let (mut s, [a, ally, _]) = TestServer::arena([
        Seat::rad(HeroId::ABADDON)
            .level(18)
            .learn(Ab::APHOTIC_SHIELD, 4)
            .passive(),
        Seat::rad(HeroId::LION)
            .east(200)
            .level(10)
            .item("item_black_king_bar")
            .passive(),
        Seat::dire(HeroId::PUDGE).east(1000).passive(),
    ])
    .build();

    // Live Dota 7029 allows casting Aphotic Shield on a debuff-immune (BKB) ally despite legacy KV flag.
    s.hero(ally).use_item("item_black_king_bar").until_cast();
    s.observe(ally).debuff_immune.assert_true();
    s.hero(a)
        .cast_on(Ab::APHOTIC_SHIELD, ally)
        .until_effect(ally, Ef::APHOTIC_SHIELD);
    s.observe(ally).has_effect(Ef::APHOTIC_SHIELD).assert_true();
}

#[test]
fn aphotic_shield_l20r_l25l_charges_octarine_and_kaya_snapshot() {
    // Keep foe at 1000u (outside 675u explosion!) so foe never dies from repeated explosions.
    let (mut s, [a, foe]) = abaddon_passive_vs(HeroId::PUDGE, 1000, 25, &[(Ab::APHOTIC_SHIELD, 4)]);
    let creep = s.spawn_demo_melee_creep(a, Team::Dire, arena_offset(200, 100));
    s.unit(creep).hold();

    // 1. L20R (+80 absorb -> 290) + L25L (2 charges, 6s restore time at R4).
    // Wait 6.2s after learning L25L so both engines start at 2 full charges.
    s.hero(a)
        .talent(TalentSlot::of::<5>())
        .talent(TalentSlot::of::<6>());
    s.advance(6.2.s());
    s.observe(a)
        .ability(Ab::APHOTIC_SHIELD)
        .charges
        .assert_eq(2);

    // Spend 2 charges back-to-back; first explodes for 290 when replaced by second.
    let m1 = s.checkpoint();
    s.hero(a)
        .cast_on(Ab::APHOTIC_SHIELD, a)
        .until_effect(a, Ef::APHOTIC_SHIELD);
    s.observe(a)
        .ability(Ab::APHOTIC_SHIELD)
        .charges
        .assert_eq(1);
    s.hero(a).cast_on(Ab::APHOTIC_SHIELD, a).until_cast();
    s.observe(a)
        .ability(Ab::APHOTIC_SHIELD)
        .charges
        .assert_eq(0);
    s.advance(100.ms());
    s.observe_damage_since(m1, creep)
        .by_ability(Ab::APHOTIC_SHIELD)
        .assert_eq(290);

    // Charge restore time at R4 is 6.0s (NOT 7.0s CD): still 0 at 5.5s, back to 1 at 6.2s.
    s.advance(5.4.s());
    s.observe(a)
        .ability(Ab::APHOTIC_SHIELD)
        .charges
        .assert_eq(0);
    s.advance(800.ms());
    s.observe(a)
        .ability(Ab::APHOTIC_SHIELD)
        .charges
        .assert_eq(1);

    // 2. Octarine Core (20% CDR in 7.42a): 6.0s restore time -> 4.8s.
    // Note: 2nd cast has a 0.3s cast point during which charge 1 is already restoring, so
    // check cleanly at 4.0s (4.3s elapsed -> 0 charges) and 5.1s (5.4s elapsed -> 1 charge).
    s.hero(a).item(ItemId::OCTARINE_CORE);
    s.advance(6.2.s());
    s.observe(a)
        .ability(Ab::APHOTIC_SHIELD)
        .charges
        .assert_eq(2);
    s.hero(a).cast_on(Ab::APHOTIC_SHIELD, a).until_cast();
    s.hero(a).cast_on(Ab::APHOTIC_SHIELD, a).until_cast();
    s.observe(a)
        .ability(Ab::APHOTIC_SHIELD)
        .charges
        .assert_eq(0);
    s.advance(4.0.s());
    s.observe(a)
        .ability(Ab::APHOTIC_SHIELD)
        .charges
        .assert_eq(0);
    s.advance(1.1.s());
    s.observe(a)
        .ability(Ab::APHOTIC_SHIELD)
        .charges
        .assert_eq(1);

    // 3. Kaya (+6% spell amp in 7.42a): 290 * 1.06 = 307.4 -> 307..308 on a fresh 0% MR creep.
    s.dispel(a, true, true);
    let creep_kaya = s.spawn_demo_melee_creep(a, Team::Dire, arena_offset(200, -100));
    s.unit(creep_kaya).hold();
    s.hero(a).item("item_kaya");
    s.hero(a)
        .cast_on(Ab::APHOTIC_SHIELD, a)
        .until_effect(a, Ef::APHOTIC_SHIELD);
    let m_kaya = s.checkpoint();
    s.hero(foe).damage_on(a, 300, DamageKind::Pure);
    s.wait_effect_end(a, Ef::APHOTIC_SHIELD);
    s.advance(100.ms());
    s.observe_damage_since(m_kaya, creep_kaya)
        .by_ability(Ab::APHOTIC_SHIELD)
        .assert_in(Interval::data("290 * 1.06 Kaya = 307.4", 307..=308));
}

#[test]
fn aphotic_shield_drop_kaya_before_break_uses_current_spell_amp() {
    let (mut s, [a, foe]) = abaddon_passive_vs(HeroId::PUDGE, 1000, 25, &[(Ab::APHOTIC_SHIELD, 4)]);
    let creep = s.spawn_demo_melee_creep(a, Team::Dire, arena_offset(200, 100));
    s.unit(creep).hold();
    s.hero(a).talent(TalentSlot::of::<5>()).item("item_kaya");

    // In-test control passing in both engines: with Kaya kept, explosion is 290 * 1.06 = 307..308.
    // L25 Abaddon INT = 67 -> max_mana = 879; + Kaya (+16 INT = +192) = 1071.
    s.observe(a).max_mana.assert_eq(1071);
    s.hero(a)
        .cast_on(Ab::APHOTIC_SHIELD, a)
        .until_effect(a, Ef::APHOTIC_SHIELD);
    let m0 = s.checkpoint();
    s.hero(foe).damage_on(a, 300, DamageKind::Pure);
    s.wait_effect_end(a, Ef::APHOTIC_SHIELD);
    s.advance(100.ms());
    s.observe_damage_since(m0, creep)
        .by_ability(Ab::APHOTIC_SHIELD)
        .assert_in(Interval::data("290 * 1.06 Kaya = 307.4", 307..=308));

    // Cast with Kaya, drop Kaya before shield breaks: live Dota 7029 evaluates spell amp dynamically
    // on explosion (290).
    s.set_hp(creep, 550);
    s.hero(a)
        .refresh_hero(true, true)
        .cast_on(Ab::APHOTIC_SHIELD, a)
        .until_effect(a, Ef::APHOTIC_SHIELD);
    s.hero(a).drop_item("item_kaya", ARENA_WEST);
    s.advance(100.ms());
    s.observe(a).max_mana.assert_eq(879);
    let m1 = s.checkpoint();
    s.hero(foe).damage_on(a, 300, DamageKind::Pure);
    s.wait_effect_end(a, Ef::APHOTIC_SHIELD);
    s.advance(100.ms());
    s.observe_damage_since(m1, creep)
        .by_ability(Ab::APHOTIC_SHIELD)
        .assert_eq(290);
}

#[test]
fn aphotic_shield_l25l_initial_charges_on_learn() {
    let (mut s, [a, _]) = abaddon_passive_vs(HeroId::PUDGE, 1000, 25, &[(Ab::APHOTIC_SHIELD, 4)]);
    // Both live Dota 7029 and DotaOSS grant 2 full charges immediately when learning L25L.
    s.observe(a)
        .ability(Ab::APHOTIC_SHIELD)
        .charges
        .assert_eq(0);
    s.hero(a).talent(TalentSlot::of::<6>());
    s.advance(100.ms());
    s.observe(a)
        .ability(Ab::APHOTIC_SHIELD)
        .charges
        .assert_eq(2);
}

#[test]
fn aphotic_shield_shard_reflect_partial_overflow_kaya_and_aoe() {
    let origin = arena_east(-350);
    let (mut s, [a, foe]) = TestServer::arena([
        Seat::rad(HeroId::ABADDON)
            .at(origin)
            .level(20)
            .learn(Ab::APHOTIC_SHIELD, 4)
            .shard()
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .at(arena_east(500))
            .level(10)
            .passive(),
    ])
    .build();

    let creep = s.spawn_demo_melee_creep(a, Team::Dire, arena_offset(-100, 120));
    let c_far = s.spawn_demo_melee_creep(a, Team::Dire, arena_offset(375, 0));
    s.unit(creep).hold();
    s.unit(c_far).hold();

    // 1. Partial absorb (100 Pure on 210 barrier): reflects 75% of 100 = 75 Magical to creep in 675u,
    // misses c_far at 725u; shield stays active.
    s.hero(a)
        .cast_on(Ab::APHOTIC_SHIELD, a)
        .until_effect(a, Ef::APHOTIC_SHIELD);
    let m1 = s.checkpoint();
    s.hero(foe).damage_on(a, 100, DamageKind::Pure);
    s.advance(100.ms());
    s.observe(a).has_effect(Ef::APHOTIC_SHIELD).assert_true();
    s.observe_damage_since(m1, creep)
        .by_ability(Ab::APHOTIC_SHIELD)
        .assert_eq(75);
    s.observe_damage_since(m1, c_far)
        .by_ability(Ab::APHOTIC_SHIELD)
        .assert_eq(0);

    // 2. Overflow break (500 Pure on remaining 110 barrier): reflects 75% of 110 = 82.5 + explodes 210 = 292..293.
    let m2 = s.checkpoint();
    s.hero(foe).damage_on(a, 500, DamageKind::Pure);
    s.wait_effect_end(a, Ef::APHOTIC_SHIELD);
    s.advance(100.ms());
    s.observe_damage_since(m2, creep)
        .by_ability(Ab::APHOTIC_SHIELD)
        .assert_in(Interval::data(
            "Shard reflect 82.5 + 210 explosion = 292..293",
            292..=293,
        ));
}

/// Live Dota 7029 verified (probe P-05): Shard Aphotic Shield reflect (100 Pure absorbed) deals
/// 75 without Kaya, and 80 (`75 * 1.06 = 79.5 -> 80`) when Abaddon carries Kaya (+6% spell amp).
/// Unattributed `damage_on` lowers with `DOTA_DAMAGE_FLAG_NO_SPELL_AMPLIFICATION` so Abaddon's
/// own Kaya does not inflate the incoming cheat blow before shield absorption.
#[test]
fn aphotic_shield_shard_reflect_with_kaya_deals_80() {
    let origin = arena_east(-350);
    let (mut s, [a, foe]) = TestServer::arena([
        Seat::rad(HeroId::ABADDON)
            .at(origin)
            .level(20)
            .learn(Ab::APHOTIC_SHIELD, 4)
            .shard()
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .at(arena_east(500))
            .level(10)
            .passive(),
    ])
    .build();
    let creep = s.spawn_demo_melee_creep(a, Team::Dire, arena_offset(-100, 120));
    s.unit(creep).hold();

    // In-test control: without Kaya, 100 Pure absorbed reflects exact 75.
    s.hero(a)
        .cast_on(Ab::APHOTIC_SHIELD, a)
        .until_effect(a, Ef::APHOTIC_SHIELD);
    let m0 = s.checkpoint();
    s.hero(foe).damage_on(a, 100, DamageKind::Pure);
    s.advance(100.ms());
    s.observe_damage_since(m0, creep)
        .by_ability(Ab::APHOTIC_SHIELD)
        .assert_eq(75);

    // With Kaya (+6% spell amp): 100 Pure absorbed reflects 75 * 1.06 = 79.5 -> 80 in both engines.
    s.dispel(a, true, true);
    s.set_hp(creep, 550);
    s.hero(a)
        .item("item_kaya")
        .refresh_hero(true, true)
        .cast_on(Ab::APHOTIC_SHIELD, a)
        .until_effect(a, Ef::APHOTIC_SHIELD);
    let m1 = s.checkpoint();
    s.hero(foe).damage_on(a, 100, DamageKind::Pure);
    s.advance(100.ms());
    s.observe_damage_since(m1, creep)
        .by_ability(Ab::APHOTIC_SHIELD)
        .assert_eq(80);
}

#[test]
fn aphotic_shield_cast_range_boundary() {
    let (mut s, [a, ally, _]) = TestServer::arena([
        Seat::rad(HeroId::ABADDON)
            .level(7)
            .learn(Ab::APHOTIC_SHIELD, 4)
            .passive(),
        Seat::rad(HeroId::LION).east(540).passive(),
        Seat::dire(HeroId::PUDGE).east(1000).passive(),
    ])
    .build();

    // 540u <= 550 cast range: casts without walking.
    s.hero(a).cast_on(Ab::APHOTIC_SHIELD, ally).until_cast();
    s.observe(a).pos.assert_eq(ARENA_WEST);

    // 620u > 550 (+48 hulls = 598): walks before casting.
    s.hero(a).at(ARENA_WEST).refresh_hero(true, true).hold();
    s.hero(ally).at(arena_east(620)).hold();
    s.hero(a).cast_on(Ab::APHOTIC_SHIELD, ally).until_cast();
    s.observe(a).pos.assert_outside(ARENA_WEST, fx(20));
}

#[test]
fn aphotic_shield_silenced_cast_rejected() {
    let (mut s, [a, ally, _]) = TestServer::arena([
        Seat::rad(HeroId::ABADDON)
            .level(7)
            .learn(Ab::APHOTIC_SHIELD, 4)
            .passive(),
        Seat::rad(HeroId::LION).east(200).passive(),
        Seat::dire(HeroId::PUDGE).east(1000).passive(),
    ])
    .build();

    // In-test control passing in both engines: unsilenced cast succeeds.
    s.hero(a)
        .cast_on(Ab::APHOTIC_SHIELD, ally)
        .until_effect(ally, Ef::APHOTIC_SHIELD);
    s.dispel(ally, true, true);
    s.hero(a).refresh_hero(true, true);

    // Silenced cast rejected on live Dota 7029.
    s.hero(a).control(a, ControlKind::Silence, 2.s());
    s.observe(a).silenced.assert_true();
    s.hero(a)
        .try_cast_on(Ab::APHOTIC_SHIELD, ally)
        .expect_any_rejected();
    s.observe(ally)
        .has_effect(Ef::APHOTIC_SHIELD)
        .assert_false();
}

/// Dota's behaviour is wrong here: Aphotic Shield stops a hit of less than one point and is none
/// the less for it. In dotaoss it pays for what it stops: `40` hits of `1` magical damage on 28 %
/// resistance take `29` of its `120`, and of the `400` that follow `309` come through.
#[test]
fn aphotic_shield_pays_for_hits_of_less_than_one_point() {
    let (mut s, [a, foe]) = TestServer::arena([
        Seat::rad(HeroId::ABADDON)
            .level(10)
            .learn(Ab::APHOTIC_SHIELD, 1)
            .items([ItemId::HEART; 3]),
        Seat::dire(HeroId::PUDGE).east(1000),
    ])
    .passive()
    .build();
    s.hero(a).refresh_hero(true, true);
    s.hero(a)
        .cast_on(Ab::APHOTIC_SHIELD, a)
        .until_effect(a, Ef::APHOTIC_SHIELD);
    let slivers = s.checkpoint();
    for _ in 0..40 {
        s.hero(foe).damage_on(a, 1, DamageKind::Magical);
    }
    s.advance(100.ms());
    s.observe_damage_since(slivers, a).assert_eq(0);

    let blow = s.checkpoint();
    s.hero(foe).damage_on(a, 400, DamageKind::Pure);
    s.advance(100.ms());
    s.observe_damage_since(blow, a)
        .expect_dota_bug(
            "dota-742a-7029-shields-stop-slivers-for-free",
            "hits of less than one point cost a spell's barrier nothing: 280 come through",
        )
        .assert_eq(309);
}

/// Live Dota 7029: when Axe's Culling Blade executes a hero wearing Aphotic Shield, the shield
/// still explodes on death and deals its full Magical burst to nearby enemies.
#[test]
fn aphotic_shield_explodes_when_wearer_is_killed_by_culling_blade() {
    let (mut s, [a, axe]) = TestServer::arena([
        Seat::rad(HeroId::ABADDON)
            .level(18)
            .learn(Ab::APHOTIC_SHIELD, 4)
            .passive(),
        Seat::dire(HeroId::AXE)
            .east(150)
            .level(18)
            .learn(Ab::CULLING_BLADE, 3)
            .item(ItemId::HEART)
            .passive(),
    ])
    .build();

    // Control: recasting Aphotic Shield explodes for 210 Magical (~146 on L18 Axe) in both engines.
    s.hero(a)
        .cast_on(Ab::APHOTIC_SHIELD, a)
        .until_effect(a, Ef::APHOTIC_SHIELD);
    s.hero(a).refresh_hero(true, true);
    let m_ctrl = s.checkpoint();
    s.hero(a).cast_on(Ab::APHOTIC_SHIELD, a).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_ctrl, axe)
        .by_ability(Ab::APHOTIC_SHIELD)
        .assert_in(Interval::data(
            "Control: recast Aphotic Shield burst",
            142..=152,
        ));

    // Executing Abaddon at 150 HP with Culling Blade still pops the shield onto Axe!
    s.set_hp(a, 150);
    let m_kill = s.checkpoint();
    s.hero(axe).cast_on(Ab::CULLING_BLADE, a).until_cast();
    s.wait_death(a);
    s.advance(150.ms());
    s.observe(a).alive.assert_false();
    s.observe_damage_since(m_kill, axe)
        .by_ability(Ab::APHOTIC_SHIELD)
        .assert_in(Interval::data(
            "Aphotic Shield explodes on Culling Blade kill (~146 Magical)",
            142..=152,
        ));
}

/// Live Dota 7029: Shard Aphotic Shield reflects 75% of Mist Coil's absorbed self-damage to
/// visible enemies within 675u, while Aphotic Shield's explosion ignores invisible enemies.
#[test]
fn aphotic_shield_shard_reflects_mist_coil_self_damage_and_skips_invisible_enemies() {
    let (mut s, [a, axe, bh, foe]) = TestServer::arena([
        Seat::rad(HeroId::ABADDON)
            .level(18)
            .skills(&[(Ab::MIST_COIL, 4), (Ab::APHOTIC_SHIELD, 4)])
            .shard()
            .passive(),
        Seat::dire(HeroId::AXE)
            .offset(180, 100)
            .level(10)
            .item(ItemId::HEART)
            .passive(),
        Seat::dire(HeroId::BOUNTY_HUNTER)
            .east(150)
            .level(10)
            .learn(Ab::SHADOW_WALK, 4)
            .item(ItemId::HEART)
            .passive(),
        Seat::dire(HeroId::LION)
            .east(550)
            .level(10)
            .item(ItemId::HEART)
            .passive(),
    ])
    .build();

    s.hero(bh).cast(Ab::SHADOW_WALK).until_cast();
    s.hero(a)
        .cast_on(Ab::APHOTIC_SHIELD, a)
        .until_effect(a, Ef::APHOTIC_SHIELD);
    s.advance(1.2.s());

    // 1. Mist Coil self-damage (128) absorbed by Shard Aphotic Shield reflects 75% (96 Magical)
    //    to visible Axe (~67 after MR), and 0 to invisible BH.
    let m_ref = s.checkpoint();
    s.hero(a).cast_on(Ab::MIST_COIL, foe).until_cast();
    s.advance(200.ms());
    s.observe_damage_since(m_ref, axe)
        .by_ability(Ab::APHOTIC_SHIELD)
        .assert_in(Interval::data(
            "Shard reflects 75% of 128 self-dmg (96 Magical -> ~67 on L10 Axe)",
            65..=70,
        ));
    s.observe_damage_since(m_ref, bh)
        .by_ability(Ab::APHOTIC_SHIELD)
        .assert_eq(0);

    // 2. Recasting Aphotic Shield bursts visible Axe (~146) and skips invisible BH (0).
    s.hero(a).refresh_hero(true, true);
    let m_pop = s.checkpoint();
    s.hero(a).cast_on(Ab::APHOTIC_SHIELD, a).until_cast();
    s.advance(150.ms());
    s.observe_damage_since(m_pop, axe)
        .by_ability(Ab::APHOTIC_SHIELD)
        .assert_in(Interval::data(
            "Aphotic Shield burst hits visible Axe",
            142..=152,
        ));
    s.observe_damage_since(m_pop, bh)
        .by_ability(Ab::APHOTIC_SHIELD)
        .assert_eq(0);
}

#[test]
#[ignore = "pv3 RED: Aphotic Shield does not burst when its illusion fades"]
fn aphotic_shield_bursts_when_the_illusion_it_covers_runs_out() {
    let (mut s, [abaddon, foe]) = TestServer::arena([
        Seat::rad(HeroId::ABADDON)
            .level(20)
            .learn(Ab::APHOTIC_SHIELD, 4)
            .item(ItemId::MANTA),
        Seat::dire(HeroId::SVEN).level(20).east(300),
    ])
    .passive()
    .build();
    let illusion = s.spawn_manta_illusions(abaddon)[0];
    s.unit(illusion).hold().disarm_self(30.s());
    s.advance(12.s());
    s.hero(abaddon)
        .cast_on(Ab::APHOTIC_SHIELD, illusion)
        .until_effect(illusion, Ef::APHOTIC_SHIELD);
    let mark = s.checkpoint();
    s.wait_for_unit_gone(illusion, 11.s());
    s.advance(100.ms());
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::APHOTIC_SHIELD)
        .assert_gt(0);
}
