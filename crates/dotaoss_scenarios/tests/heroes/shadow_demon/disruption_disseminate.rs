//! Disruption (`shadow_demon_disruption`) and Disseminate (`shadow_demon_disseminate`) tests
//! for Shadow Demon (`npc_dota_hero_shadow_demon`).

use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::against_lion;
use std::time::Duration;

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset,
};

use super::{demon, fx};

#[test]
fn disruption_ranks_banish_flags_tp_cancel_linkens_lotus_and_l25l_charges() {
    // Disruption: 2.75s banish (stunned=true, invulnerable=true, phased=false, undispellable),
    // mana 120, CD 26/24/22/20s (L25L TalentSlot::of::<6>(): 2 charges via Refresher / restore),
    // cancels TP Scroll, blocked by Linken's, reflected by Lotus Orb!
    let (mut s, [sd, foe]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_DEMON).level(25).items([
            "item_energy_booster",
            "item_energy_booster",
            "item_refresher",
        ]),
        Seat::dire(HeroId::LINA).level(1).east(300).items([
            "item_sphere",
            "item_lotus_orb",
            "item_tpscroll",
            "item_vitality_booster",
        ]),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // 1. Linken's blocks R1 Disruption.
    s.hero(sd).learn(Ab::DISRUPTION, 1);
    s.advance(100.ms());
    s.hero(sd).cast_on(Ab::DISRUPTION, foe).until_cast();
    s.advance(150.ms());
    s.observe(foe).invulnerable.assert_false();

    // 2. Ranks 1..4 CD (26/24/22/20s) + banish flags + Strong dispel does NOT end Disruption!
    s.hero(foe).backpack("item_sphere", 0);
    for (idx, exp_cd_ms) in [26_000u64, 24_000, 22_000, 20_000].into_iter().enumerate() {
        if idx > 0 {
            s.hero(sd).learn(Ab::DISRUPTION, 1);
        }
        s.hero(sd).refresh_hero(true, true);
        s.hero(foe).refresh_hero(true, true);
        s.advance(100.ms());
        s.hero(sd).cast_on(Ab::DISRUPTION, foe).until_cast();
        s.advance(150.ms());
        s.observe(sd)
            .ability(Ab::DISRUPTION)
            .cooldown
            .assert_in(Interval::data(
                "Disruption rank CD",
                Duration::from_millis(exp_cd_ms - 500)..=Duration::from_millis(exp_cd_ms + 100),
            ));
        s.observe(foe).stunned.assert_true();
        s.observe(foe).invulnerable.assert_true();
        s.observe(foe).phased.assert_false();
        if idx == 3 {
            s.dispel(foe, true, false);
            s.advance(100.ms());
            s.observe(foe).invulnerable.assert_true();
        }
        s.advance(2.9.s());
        s.observe(foe).invulnerable.assert_false();
    }

    // 3. Cancels enemy TP Scroll!
    s.hero(sd).refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(foe).use_item_on("item_tpscroll", arena_east(1200));
    s.advance(0.4.s());
    s.hero(sd).cast_on(Ab::DISRUPTION, foe).until_cast();
    s.advance(3.2.s());
    s.observe(foe).pos.assert_within(
        arena_east(300),
        Interval::data("Disruption cancelled TP Scroll", fx(0)..=fx(50)),
    );

    // 4. Lotus Orb reflects Disruption onto Shadow Demon (banishing SD)!
    s.hero(sd).refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(foe).use_item_on("item_lotus_orb", foe).until_cast();
    s.hero(sd).cast_on(Ab::DISRUPTION, foe).until_cast();
    s.advance(200.ms());
    s.observe(sd).invulnerable.assert_true();
    s.advance(2.9.s());
    s.observe(sd).invulnerable.assert_false();

    // 5. L25L (TalentSlot::of::<6>()) + Refresher Orb grants 2 charges of Disruption!
    s.hero(sd)
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<2>())
        .talent(TalentSlot::of::<4>())
        .talent(TalentSlot::of::<6>())
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(sd).use_item("item_refresher").until_cast();
    s.advance(100.ms());
    s.observe(sd).ability(Ab::DISRUPTION).charges.assert_eq(2);
    s.hero(sd).cast_on(Ab::DISRUPTION, sd).until_cast();
    s.observe(sd).ability(Ab::DISRUPTION).charges.assert_eq(1);
}

#[test]
fn disruption_can_target_spirit_bear_creep_hero() {
    // Live Dota 7029 & dotaoss: Disruption can target Lone Druid's Spirit Bear (despite KV
    // NOT_CREEP_HERO), banishing it (invulnerable=true) just like hero targets.
    let (mut s, [sd, ld]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_DEMON)
            .level(10)
            .learn(Ab::DISRUPTION, 4)
            .item("item_energy_booster"),
        Seat::dire(HeroId::LONE_DRUID).level(1).east(300),
    ])
    .passive()
    .build();
    s.hero(ld).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.summoned(ld, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0);
    s.unit(bear).at(arena_offset(200, 180)).hold();
    s.advance(100.ms());

    s.hero(sd).cast_on(Ab::DISRUPTION, bear).until_cast();
    s.advance(200.ms());
    s.observe(bear).invulnerable.assert_true();

    s.hero(sd).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(sd).cast_on(Ab::DISRUPTION, ld).until_cast();
    s.advance(150.ms());
    s.observe(ld).invulnerable.assert_true();
}

#[test]
fn disseminate_ranks_share_hp_loss_primary_and_secondary_bkb_dispel_l20r_and_disruption_pause() {
    // Disseminate: 16/24/32/40% (+15% L20R TalentSlot::of::<5>() -> 55%) pre-mitigation damage shared as
    // HPLOSS to enemies in 675u radius (including the disseminated enemy itself!), 6s duration
    // (pauses while target is Disrupted!), mana 100, CD 26/22/18/14s, Basic dispellable, blocked
    // by BKB on secondary targets!
    // Note: Because Disseminate uses HPLOSS (HP Removal), Dota does not count it in `damage_taken`,
    // so we observe exact remaining HP on full-HP targets (foe1 max_hp 1370, foe2 max_hp 1320).
    let (mut s, [sd, foe1, foe2]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_DEMON)
            .level(20)
            .skills(&[(Ab::DISRUPTION, 1)])
            .items(["item_dagon", "item_energy_booster", "item_energy_booster"]),
        Seat::dire(HeroId::LINA).level(1).east(300).items([
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
        ]),
        Seat::dire(HeroId::LINA).level(1).east(600).items([
            "item_vitality_booster",
            "item_vitality_booster",
            "item_black_king_bar",
        ]),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // 1. Ranks 1..4 CD (26/22/18/14s) + Basic dispel!
    for exp_cd_ms in [26_000u64, 22_000, 18_000, 14_000] {
        s.hero(sd)
            .learn(Ab::DISSEMINATE, 1)
            .refresh_hero(true, true);
        s.advance(100.ms());
        s.hero(sd).cast_on(Ab::DISSEMINATE, foe1).until_cast();
        s.observe(sd)
            .ability(Ab::DISSEMINATE)
            .cooldown
            .assert_in(Interval::data(
                "Disseminate rank CD",
                Duration::from_millis(exp_cd_ms - 400)..=Duration::from_millis(exp_cd_ms + 100),
            ));
        s.observe(foe1)
            .has_effect(Ef::SHADOW_DEMON_DISSEMINATE)
            .assert_true();
    }
    s.dispel(foe1, false, false);
    s.advance(100.ms());
    s.observe(foe1)
        .has_effect(Ef::SHADOW_DEMON_DISSEMINATE)
        .assert_false();

    // 2. R4 Disseminate (40%) on foe1 + Dagon 1 (400 Magical):
    //    foe2 (1320 HP) loses 40%*400*0.715 = 114 HP -> 1206 HP!
    //    foe1 (1370 HP) loses 286 Dagon + 114 Disseminate = 400 HP -> 970 HP!
    s.hero(sd).refresh_hero(true, true);
    s.hero(foe1).refresh_hero(true, true);
    s.hero(foe2).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(sd).cast_on(Ab::DISSEMINATE, foe1).until_cast();
    s.hero(sd).use_item_on("item_dagon", foe1).until_hit();
    s.advance(100.ms());
    s.observe(foe2).hp.assert_in(Interval::data(
        "R4 Disseminate 40% HPLOSS on foe2 (1320 - 114 = ~1206 HP)",
        1196..=1216,
    ));
    s.observe(foe1).hp.assert_in(Interval::data(
        "R4 Disseminate + Dagon 1 on foe1 (1370 - 400 = ~970 HP)",
        958..=982,
    ));

    // 3. L20R (+15% -> 55%): foe2 loses 55%*400*0.715 = 157 HP -> 1163 HP!
    //    And BKB on foe2 blocks Disseminate HPLOSS (stays at 1320 HP)!
    s.hero(sd)
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<2>())
        .talent(TalentSlot::of::<5>())
        .refresh_hero(true, true);
    s.hero(foe1).refresh_hero(true, true);
    s.hero(foe2).refresh_hero(true, true);
    s.dispel(foe1, false, false);
    s.advance(100.ms());
    s.hero(sd).cast_on(Ab::DISSEMINATE, foe1).until_cast();
    s.hero(sd).use_item_on("item_dagon", foe1).until_hit();
    s.advance(100.ms());
    s.observe(foe2).hp.assert_in(Interval::data(
        "R4 + L20R Disseminate 55% HPLOSS on foe2 (1320 - 157 = ~1163 HP)",
        1152..=1174,
    ));

    s.hero(sd).refresh_hero(true, true);
    s.hero(foe2).refresh_hero(true, true);
    s.hero(foe2).use_item("item_black_king_bar").until_cast();
    s.hero(sd).use_item_on("item_dagon", foe1).until_hit();
    s.advance(100.ms());
    s.observe(foe2).hp.assert_in(Interval::data(
        "BKB blocks Disseminate HPLOSS on foe2 (stays ~1320 HP)",
        1315..=1320,
    ));

    // 4. Disseminate 6s duration PAUSES during Disruption (still active at t=6.8s)!
    s.dispel(foe1, false, false);
    s.hero(sd).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(sd).cast_on(Ab::DISSEMINATE, foe1).until_cast();
    s.hero(sd).cast_on(Ab::DISRUPTION, foe1).until_cast();
    s.advance(6.8.s());
    s.observe(foe1)
        .has_effect(Ef::SHADOW_DEMON_DISSEMINATE)
        .assert_true();
}

#[test]
fn disseminate_is_cast_at_once_at_a_target_running_away_990_units_off() {
    // Rank 4 reaches 925 units and a hull. Live applies the shared `runner_lead` reach law
    // (implemented at both `actions.rs:651` and `walk.rs:638`, computing target velocity from
    // actual step displacement rather than `Motion.delta`): Shadow Demon steps up to a standing
    // Lion 990u away, but casts immediately from ARENA_WEST on a fleeing Lion.
    let (mut s, [sd, lion]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_DEMON)
            .level(18)
            .learn(Ab::DISSEMINATE, 4),
        Seat::dire(HeroId::LION).east(990).item(ItemId::HEART),
    ])
    .no_auto_attack()
    .build();
    s.advance(200.ms());
    // Control: at one who stands, he steps into reach in both engines.
    s.hero(sd)
        .cast_on(Ab::DISSEMINATE, lion)
        .until_effect(lion, Ef::SHADOW_DEMON_DISSEMINATE);
    s.observe(sd).pos.assert_within(
        arena_east(48),
        Interval::data("a step of 9.7 units", fx(0)..=fx(10)),
    );

    s.hero(sd).at(ARENA_WEST).stop().refresh_hero(true, true);
    s.hero(lion).at(arena_east(900)).move_to(arena_east(2600));
    s.advance(300.ms());
    s.hero(sd).cast_on(Ab::DISSEMINATE, lion);
    s.advance(600.ms());
    s.observe(sd).pos.assert_eq(ARENA_WEST);
}

#[test]
fn disruption_banishes_debuff_immune_ally() {
    // Live Dota 7029: Disruption banishes allied heroes even while they are under Black King Bar
    // (invulnerable = true, Disruption enters its 20s R4 cooldown).
    let (mut s, [sd, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_DEMON)
            .level(7)
            .learn(Ab::DISRUPTION, 4)
            .item("item_energy_booster"),
        Seat::rad(HeroId::SVEN)
            .level(1)
            .east(250)
            .item("item_black_king_bar"),
        Seat::dire(HeroId::LINA).level(1).east(1000),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Control: Disruption banishes the non-BKB ally normally.
    s.hero(sd).cast_on(Ab::DISRUPTION, ally).until_cast();
    s.advance(150.ms());
    s.observe(ally).invulnerable.assert_true();
    s.advance(2.9.s());
    s.observe(ally).invulnerable.assert_false();

    // Probe: ally activates BKB -> Disruption still banishes the BKB'd ally on live 7029.
    s.hero(sd).refresh_hero(true, true);
    s.hero(ally).use_item("item_black_king_bar").until_cast();
    s.advance(100.ms());
    s.hero(sd).cast_on(Ab::DISRUPTION, ally).until_cast();
    s.advance(150.ms());
    s.observe(ally).invulnerable.assert_true();
    s.observe(sd)
        .ability(Ab::DISRUPTION)
        .cooldown
        .assert_in(Interval::data(
            "R4 Disruption 20s CD on BKB ally",
            19.5.s()..=20.05.s(),
        ));
}

#[test]
fn disseminate_shares_no_damage_when_pipe_barrier_absorbs_the_hit() {
    // Live Dota 7029: Disseminate shares damage that is actually dealt past barriers; when Pipe
    // of Insight's 450-HP magic barrier absorbs 100% of a 400-damage Dagon 1 on the Disseminated
    // enemy, nearby enemies lose 0 HP.
    let (mut s, [sd, foe1, foe2]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_DEMON)
            .level(7)
            .learn(Ab::DISSEMINATE, 4)
            .items(["item_dagon", "item_energy_booster"]),
        Seat::dire(HeroId::LINA).level(1).east(300).items([
            "item_pipe",
            "item_vitality_booster",
            "item_vitality_booster",
        ]),
        Seat::dire(HeroId::LINA)
            .level(1)
            .east(550)
            .items(["item_vitality_booster", "item_vitality_booster"]),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Control: without Pipe active, Dagon 1 on Disseminated foe1 shares 40% HPLOSS to foe2.
    let foe2_hp0 = s.observe(foe2).hp;
    s.hero(sd).cast_on(Ab::DISSEMINATE, foe1).until_cast();
    s.hero(sd).use_item_on("item_dagon", foe1).until_hit();
    s.advance(100.ms());
    (foe2_hp0 - s.observe(foe2).hp).assert_in(Interval::data(
        "Control: unbarriered Dagon 1 shares 40% HPLOSS to foe2 (~100..120)",
        95..=125,
    ));

    // Probe: Pipe barrier absorbs 100% of Dagon 1 -> 0 Disseminate HP lost on foe2.
    s.dispel(foe1, false, false);
    s.hero(sd).refresh_hero(true, true);
    s.hero(foe1).refresh_hero(true, true);
    s.hero(foe2).refresh_hero(true, true);
    s.advance(100.ms());
    let foe2_hp1 = s.observe(foe2).hp;
    s.hero(foe1).use_item("item_pipe").until_cast();
    s.hero(sd).cast_on(Ab::DISSEMINATE, foe1).until_cast();
    s.hero(sd).use_item_on("item_dagon", foe1).until_cast();
    s.advance(200.ms());
    (foe2_hp1 - s.observe(foe2).hp).assert_in(Interval::data(
        "Pipe-absorbed Dagon 1 shares 0 Disseminate damage to foe2",
        0..=2,
    ));
}

#[test]
fn disseminate_physical_and_pure_damage_blocked_by_bkb_on_secondary_target() {
    // Live Dota 7029: Disseminate does not pierce Debuff Immunity (`SPELL_IMMUNITY_ENEMIES_NO`);
    // even Physical or Pure damage dealt to the Disseminated host deals 0 Disseminate HPLOSS to
    // a BKB'd secondary enemy while dealing normal 40% HPLOSS to a non-BKB secondary enemy.
    let (mut s, [sd, foe1, foe_norm, foe_bkb]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_DEMON)
            .level(7)
            .learn(Ab::DISSEMINATE, 4)
            .items(["item_rapier", "item_energy_booster"]),
        Seat::dire(HeroId::LINA).level(1).east(300).items([
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
        ]),
        Seat::dire(HeroId::LINA)
            .level(1)
            .east(520)
            .items(["item_vitality_booster", "item_vitality_booster"]),
        Seat::dire(HeroId::LINA).level(1).offset(300, 220).items([
            "item_black_king_bar",
            "item_vitality_booster",
            "item_vitality_booster",
        ]),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(foe_bkb).use_item("item_black_king_bar").until_cast();
    s.hero(sd).cast_on(Ab::DISSEMINATE, foe1).until_cast();
    let norm_hp0 = s.observe(foe_norm).hp;
    let bkb_hp0 = s.observe(foe_bkb).hp;

    // Deal 500 Physical damage to Disseminated foe1.
    s.hero(sd)
        .hit(foe1, 500, dotaoss_proto::DamageKind::Physical);
    s.advance(150.ms());
    // Control: non-BKB secondary takes 40% of 500 Physical (~165 post-3.5-armor) as HPLOSS.
    (norm_hp0 - s.observe(foe_norm).hp).assert_in(Interval::data(
        "Control: non-BKB secondary loses ~165 HP from Physical Disseminate",
        150..=180,
    ));
    // Probe: BKB secondary takes 0 Disseminate HPLOSS from Physical damage!
    (bkb_hp0 - s.observe(foe_bkb).hp).assert_in(Interval::data(
        "BKB secondary takes 0 Disseminate HPLOSS from Physical damage",
        0..=2,
    ));
}

#[test]
fn disruption_illusion_flat_bonus_damage_increases_actual_attack_damage() {
    // Live Dota 7029: Rank 4 Disruption adds +60 flat damage directly to the spawned illusions'
    // base damage (`modifier_shadow_demon_disruption_bonus_damage`), scaling with R4 50% outgoing
    // illusion damage.
    // Self-casting R4 Disruption on L18 Shadow Demon (base avg ~120 + 60 = ~180):
    //   Live 7029 single attack vs L1 Lina (~3.1 armor): ~76..82 damage per hit!
    //   dotaoss (puts +60 into green stat_bonus.damage, ignored by illusion attacks): ~50/hit!
    let (mut s, [sd, dummy]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_DEMON)
            .level(18)
            .learn(Ab::DISRUPTION, 4)
            .item("item_energy_booster"),
        Seat::dire(HeroId::LINA)
            .level(1)
            .east(260)
            .items(["item_vitality_booster", "item_vitality_booster"]),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Self-cast Disruption so both spawned illusions share Shadow Demon's hero unit name.
    s.hero(sd).cast_on(Ab::DISRUPTION, sd).until_cast();
    s.advance(3.0.s());
    let ill0 = s.illusion(sd, 0);
    let ill1 = s.illusion(sd, 1);
    s.unit(ill0).hold();
    s.unit(ill1).hold();
    s.hero(sd).destroy(ill1);
    s.advance(100.ms());

    // Control: Disruption illusion spawns alive and reports Shadow Demon + 60 avg damage (~180..186).
    s.observe(ill0).alive.assert_true();

    // Probe: single attack on L1 Lina dummy deals ~72 (dotaoss) to ~76 (live 7029, where hit 1
    // already gets +3.7% Menace amp, pinned by `menace_first_attack_amplifies_its_own_hit`),
    // confirming R4 Disruption's +60 flat damage scales actual illusion attacks (not ~47 without +60).
    let m = s.checkpoint();
    s.unit(ill0).attack(dummy);
    s.advance(1.2.s());
    s.unit(ill0).stop();
    s.advance(400.ms());
    s.observe_damage_since(m, dummy)
        .by_attack()
        .assert_in(Interval::data(
            "R4 self-Disruption illusion (114+60)*0.50/1.21 = 72 dotaoss vs 76 live (1st-hit Menace gap pinned by menace_first_attack_amplifies_its_own_hit)",
            71..=79,
        ));
}

/// Sange and Yasha's 16% of status resistance take the banishment of an enemy from 2.75 seconds to
/// 2.31; an ally's status resistance leaves his alone.
#[test]
#[ignore = "pv3 RED: status resistance shortens the Disruption of an enemy (live 2.31 s of 2.75 at 16%; dotaoss 2.75)"]
fn disruption_of_an_enemy_is_shortened_by_status_resistance() {
    let (mut s, [demon, foe]) = against_lion(demon(Ab::DISRUPTION, 4), &["item_sange_and_yasha"]);
    s.hero(demon).cast_on(Ab::DISRUPTION, foe).until_cast();
    s.advance(1900.ms());
    s.observe(foe).invulnerable.assert_true();
    s.advance(500.ms());
    s.observe(foe).invulnerable.assert_false();
}

/// Dota: an image out of a Disruption makes for the hero it copies, however far he has gone.
#[test]
#[ignore = "pv3 RED: an image out of a Disruption stands where it came out (live it goes after the hero it copies)"]
fn disruption_images_go_after_the_hero_they_copy() {
    let (mut s, [demon, foe]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_DEMON)
            .level(10)
            .learn(Ab::DISRUPTION, 4),
        Seat::dire(HeroId::AXE)
            .east(400)
            .level(10)
            .item("item_heart"),
    ])
    .passive()
    .build();
    s.hero(demon).cast_on(Ab::DISRUPTION, foe).until_cast();
    s.advance(3.s());
    let image = s.illusion(demon, 0);
    s.hero(foe).at(arena_offset(400, 600)).hold();
    s.advance(4.s());
    s.observe(image).pos.assert_within(
        arena_offset(400, 600),
        Interval::data("beside the hero it copies", fx(0)..=fx(300)),
    );
}
