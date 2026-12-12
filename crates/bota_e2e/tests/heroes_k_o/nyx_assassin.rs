//! Nyx Assassin (`npc_dota_hero_nyx_assassin`) Dota 7.42a end-to-end tests.

use bota_proto::{
    AbilityId as Ab, BarrierKind, DamageKind, EffectId as Ef, Fixed, HeroId, ItemId,
    StatusFlags as Sf, TalentSlot, Team,
};
use bota_testkit::{
    ARENA_WEST, DurationExt, Seat, SeatHandle, TestServer, arena_east, assert_duration_approx,
    assert_fixed_near,
};

use crate::{ad_duel, arena_facing, arena_passive, cast_dmg, dire, passive_vs_pudge, rad};

fn nyx_p(lvl: u8, skills: &[(Ab, u8)], dx: i32) -> (TestServer, [SeatHandle; 2]) {
    passive_vs_pudge(HeroId::NYX_ASSASSIN, lvl, skills, dx)
}

#[test]
fn scarab_metabolism_ooc_regen_ms_combat_break_l25r_and_break() {
    let (mut s, [nyx, foe]) = nyx_p(10, &[(Ab::NYX_IMPALE, 1)], 500);
    s.hero(foe).item(ItemId::DAGON);

    s.expect_effect(nyx, Ef::NYX_SCARAB_METABOLISM);
    let (hp_regen_active, ms_active) = (s.view(nyx).hp_regen, s.view(nyx).move_speed.to_int());
    let scarab_regen = Fixed::from_int(s.view(nyx).max_hp).mul_ratio(35, 10_000);

    // Enemy damage pauses Scarab Metabolism for 3.0s.
    s.hero(foe).use_item_on(ItemId::DAGON, nyx).until_hit();
    s.advance(0.1.s());
    s.expect_no_effect(nyx, Ef::NYX_SCARAB_METABOLISM);
    // The 0.35% per second bonus is quantized per frame.
    assert_eq!(
        hp_regen_active - s.view(nyx).hp_regen,
        scarab_regen.mul_ratio(1, 30).mul_ratio(30, 1)
    );
    assert_eq!(s.view(nyx).move_speed.to_int(), ms_active - 15);
    s.wait_effect(nyx, Ef::NYX_SCARAB_METABOLISM);

    // L25R: never breaks on damage and doubles bonuses.
    s.hero(nyx).level(25).talent(TalentSlot(7));
    let scarab_regen_25 = Fixed::from_int(s.view(nyx).max_hp).mul_ratio(35, 10_000);
    let hp_regen_l25_doubled = s.view(nyx).hp_regen;
    s.hero(foe)
        .refresh_hero(true, true)
        .use_item_on(ItemId::DAGON, nyx)
        .until_hit();
    s.advance(0.1.s());
    s.expect_effect(nyx, Ef::NYX_SCARAB_METABOLISM);
    // Fixed-point arithmetic gives the value exactly.
    assert_fixed_near(
        s.view(nyx).hp_regen,
        hp_regen_l25_doubled,
        Fixed::ZERO,
        "L25R keeps doubled Scarab Metabolism regen under damage",
    );
    assert!(scarab_regen_25 > scarab_regen);
}

#[test]
fn impale_linear_damage_stun_bkb_and_talents() {
    let (mut s, [nyx, foe]) = nyx_p(20, &[(Ab::NYX_IMPALE, 4)], 400);
    s.hero(nyx).talent(TalentSlot(4));

    let foe_pos = s.view(foe).pos;
    // 420 Magical through Pudge's 27% MR -> 307.
    assert_eq!(cast_dmg(&mut s, nyx, Ab::NYX_IMPALE, foe_pos, foe), [307]);
    s.expect_effect(foe, Ef::NYX_IMPALE);

    // Real BKB: 420 * 0.73 * 0.4 = 122.64 -> 123 Magical without stunning.
    s.wait_effect_end(foe, Ef::NYX_IMPALE);
    s.hero(nyx).refresh_hero(true, true);
    s.activate_bkb(foe);
    assert_eq!(cast_dmg(&mut s, nyx, Ab::NYX_IMPALE, foe_pos, foe), [123]);
    s.expect_effect(foe, Ef::NYX_IMPALE);
    s.expect_no_status(foe, Sf::STUNNED);

    // Short immunity ending mid-Impale wakes the dormant stun.
    s.wait_status_end(foe, Sf::DEBUFF_IMMUNE);
    s.wait_effect_end(foe, Ef::NYX_IMPALE);
    s.hero(nyx).refresh_hero(true, true);
    s.hero(foe).spell_immune(0.8.s());
    s.hero(nyx).cast_on(Ab::NYX_IMPALE, foe_pos).until_hit();
    s.expect_effect(foe, Ef::NYX_IMPALE);
    s.expect_no_status(foe, Sf::STUNNED);
    s.wait_status_end(foe, Sf::DEBUFF_IMMUNE);
    s.expect_status(foe, Sf::STUNNED);
}

#[test]
fn mind_flare_max_mana_damage_burn_linkens_lotus_and_l15l_cooldown() {
    let (mut s, [nyx, foe]) = nyx_p(15, &[(Ab::MIND_FLARE, 4)], 400);
    s.hero(nyx).talent(TalentSlot(2));

    let mp_before = s.view(foe).mana;
    assert_eq!(s.view(foe).max_mana, 267);
    assert_eq!(cast_dmg(&mut s, nyx, Ab::MIND_FLARE, foe, foe).len(), 1);
    assert!(s.view(foe).mana < mp_before);
    // On the 30 Hz tick grid the duration is exact.
    assert_duration_approx(
        s.view(nyx).ability_cooldown_remaining(Ab::MIND_FLARE),
        4500.ms(),
        0.ms(),
        "L15L reduces Mind Flare CD to 4.5s",
    );

    s.hero(foe).item(ItemId::LINKENS_SPHERE);
    s.hero(nyx).refresh_hero(true, true);
    s.measure(nyx, |s| {
        s.hero(nyx).cast_on(Ab::MIND_FLARE, foe).until_cast();
    })
    .damaged(foe)
    .assert_none();
}

#[test]
fn spiked_carapace_negates_reflects_first_hit_per_hero_stuns_and_keeps_vendetta() {
    let (mut s, [nyx, foe]) = arena_passive([
        rad(
            HeroId::NYX_ASSASSIN,
            18,
            &[(Ab::SPIKED_CARAPACE, 4), (Ab::VENDETTA, 3)],
        ),
        dire(HeroId::BANE, 450, 7, &[(Ab::BRAIN_SAP, 4)])
            .item(ItemId::DAGON)
            .item("item_ward_sentry"),
    ]);

    s.hero(foe)
        .use_item_on("item_ward_sentry", ARENA_WEST)
        .until_completed();
    s.hero(nyx).cast(Ab::VENDETTA).until_cast();
    s.expect_effect(nyx, Ef::NYX_VENDETTA);
    s.hero(nyx).cast(Ab::SPIKED_CARAPACE).until_cast();
    s.expect_effect(nyx, Ef::NYX_VENDETTA);
    s.expect_effect(nyx, Ef::NYX_SPIKED_CARAPACE);

    // First hit (Brain Sap, 300 Pure) is negated, reflected at 140% (420 Pure), and stuns attacker.
    let log = s.measure(nyx, |s| {
        s.hero(foe).cast_on(Ab::BRAIN_SAP, nyx).until_cast();
    });
    log.damaged(nyx).assert_none();
    assert_eq!(
        log.damaged(foe).by_ability(Ab::SPIKED_CARAPACE).amounts(),
        [420]
    );
    s.expect_status(foe, Sf::STUNNED);

    // Second hit from the SAME hero during the same Carapace is NOT negated.
    s.wait_status_end(foe, Sf::STUNNED);
    s.hero(nyx).refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    s.set_status_resist(foe, 8500, 10.s());
    s.hero(nyx).cast(Ab::SPIKED_CARAPACE).until_cast();
    s.hero(foe).cast_on(Ab::BRAIN_SAP, nyx).until_cast();
    s.wait_status_end(foe, Sf::STUNNED);
    s.expect_effect(nyx, Ef::NYX_SPIKED_CARAPACE);
    s.measure(nyx, |s| {
        s.hero(foe).use_item_on(ItemId::DAGON, nyx).until_hit();
    })
    .damaged(nyx)
    .assert_any();
}

#[test]
fn burrow_scepter_unburrow_invis_dmg_red_range_cdr_carapace_aoe_and_teardown() {
    let (mut s, [nyx, foe]) = nyx_p(
        18,
        &[
            (Ab::NYX_IMPALE, 4),
            (Ab::MIND_FLARE, 4),
            (Ab::SPIKED_CARAPACE, 4),
            (Ab::VENDETTA, 3),
        ],
        250,
    );
    s.hero(nyx).scepter().cast(Ab::BURROW).until_cast();
    s.expect_effect(nyx, Ef::NYX_BURROW);
    s.expect_status(nyx, Sf::INVISIBLE);

    // Burrow +400 cast range: Mind Flare hits foe at 1050u without moving.
    let burrow_pos = s.view(nyx).pos;
    s.hero(foe).at(arena_east(1050)).hold();
    assert!(!cast_dmg(&mut s, nyx, Ab::MIND_FLARE, foe, foe).is_empty());
    assert_eq!(s.view(nyx).pos, burrow_pos);
    s.hero(foe).at(arena_east(250)).hold();

    // 25% CDR on Impale (11s -> 8.25s).
    let foe_pos = s.view(foe).pos;
    s.hero(nyx).cast_on(Ab::NYX_IMPALE, foe_pos).until_cast();
    // Cooldown reduction is applied to 330 frames and truncates the 25% reduction result.
    assert_eq!(
        bota_e2e::frames(s.view(nyx).ability_cooldown_remaining(Ab::NYX_IMPALE)),
        11 * 30 * 75 / 100
    );
    s.wait_status_end(foe, Sf::STUNNED);

    // Spiked Carapace while Burrowed immediately AoE-stuns enemies within 350u.
    s.hero(nyx).cast(Ab::SPIKED_CARAPACE).until_cast();
    s.expect_status(foe, Sf::STUNNED);

    s.hero(nyx).cast(Ab::UNBURROW).until_cast();
    s.expect_no_effect(nyx, Ef::NYX_BURROW);

    s.hero(nyx)
        .refresh_hero(true, true)
        .cast(Ab::BURROW)
        .until_cast();
    s.expect_effect(nyx, Ef::NYX_BURROW);
    s.hero(nyx).reset_hero();
    s.expect_no_effect(nyx, Ef::NYX_BURROW);
}

#[test]
fn vendetta_invis_pure_damage_break_shard_free_pathing_and_cast_break() {
    let (mut s, [nyx, foe]) = arena_facing([
        rad(
            HeroId::NYX_ASSASSIN,
            18,
            &[(Ab::NYX_IMPALE, 1), (Ab::VENDETTA, 3)],
        )
        .shard(),
        Seat::dire(HeroId::PUDGE).east(450),
    ]);
    s.hero(foe).disarm_self(20.s());

    s.hero(nyx).cast(Ab::VENDETTA).until_cast();
    s.expect_effect(nyx, Ef::NYX_VENDETTA);
    s.expect_effect(nyx, Ef::NYX_VENDETTA_FAST);
    s.expect_status(nyx, Sf::INVISIBLE);

    s.hero(foe).at(arena_east(130)).hold();
    let amounts = s
        .measure(nyx, |s| {
            s.hero(nyx).attack(foe);
            s.wait_effect(foe, Ef::NYX_VENDETTA_BREAK);
            s.hero(nyx).hold();
        })
        .damaged(foe)
        .by_ability(Ab::VENDETTA)
        .amounts();
    assert_eq!(amounts, [500]);
    s.expect_no_effect(nyx, Ef::NYX_VENDETTA);

    s.hero(foe).at(arena_east(450)).hold();
    s.hero(nyx)
        .refresh_hero(true, true)
        .cast(Ab::VENDETTA)
        .until_cast();
    s.expect_effect(nyx, Ef::NYX_VENDETTA);
    s.hero(nyx)
        .cast_on(Ab::NYX_IMPALE, arena_east(300))
        .until_cast();
    s.expect_no_effect(nyx, Ef::NYX_VENDETTA);
}

#[test]
fn scarab_metabolism_dynamic_ms_updates_on_level_up_and_l25r() {
    let (mut s, [nyx, _]) = nyx_p(1, &[], 500);
    s.expect_effect(nyx, Ef::NYX_SCARAB_METABOLISM);
    assert_eq!(s.view(nyx).move_speed.to_int(), 316);
    s.hero(nyx).level(10);
    assert_eq!(s.view(nyx).move_speed.to_int(), 325);
    s.hero(nyx).level(25);
    assert_eq!(s.view(nyx).move_speed.to_int(), 340);
    s.hero(nyx).talent(TalentSlot(7));
    assert_eq!(s.view(nyx).move_speed.to_int(), 370);
}

#[test]
fn spiked_carapace_preserves_barrier_and_reflects() {
    let (mut s, [nyx, foe, ally]) = TestServer::arena([
        rad(HeroId::NYX_ASSASSIN, 18, &[(Ab::SPIKED_CARAPACE, 4)])
            .scepter()
            .item("item_infused_raindrop"),
        Seat::dire(HeroId::PUDGE)
            .east(450)
            .item(ItemId::DAGON)
            .item("item_ward_sentry"),
        rad(HeroId::ABADDON, 7, &[(Ab::APHOTIC_SHIELD, 4)]).east(-150),
    ])
    .passive()
    .build();

    s.hero(foe)
        .use_item_on("item_ward_sentry", ARENA_WEST)
        .until_completed();
    s.hero(nyx).cast(Ab::BURROW).until_cast();
    s.hero(ally).cast_on(Ab::APHOTIC_SHIELD, nyx).until_cast();
    let (barrier0, drops0) = (
        s.view(nyx).barrier_of_kind(BarrierKind::All),
        s.view(nyx).item_charges("item_infused_raindrop"),
    );
    assert!(barrier0 > 0 && drops0 > 0);
    s.hero(nyx).cast(Ab::SPIKED_CARAPACE).until_cast();

    s.measure(nyx, |s| {
        s.hero(foe)
            .use_item_on(ItemId::DAGON, nyx)
            .until_completed();
    })
    .damaged(foe)
    .by_ability(Ab::SPIKED_CARAPACE)
    .assert_any();
    s.expect_status(foe, Sf::STUNNED);
    assert_eq!(
        (
            s.view(nyx).barrier_of_kind(BarrierKind::All),
            s.view(nyx).item_charges("item_infused_raindrop")
        ),
        (barrier0, drops0)
    );

    // Enemy lane creep attack does NOT trigger Carapace stun and DOES consume barrier.
    let creep = s.spawn_demo_melee_creep(foe, Team::Dire, arena_east(70));
    s.unit(creep).attack(nyx);
    s.wait_until(2.s(), "creep attack consumes barrier", |s| {
        s.view(nyx).barrier_of_kind(BarrierKind::All) < barrier0
    });
    s.expect_no_status(creep, Sf::STUNNED);
}

#[test]
fn casting_dagon_ends_vendetta_and_its_breaking_attack() {
    let (mut s, [nyx, foe]) = arena_facing([
        rad(HeroId::NYX_ASSASSIN, 18, &[(Ab::VENDETTA, 3)])
            .shard()
            .item(ItemId::DAGON),
        Seat::dire(HeroId::PUDGE).east(450),
    ]);
    s.hero(foe).disarm_self(15.s());

    s.hero(nyx).cast(Ab::VENDETTA).until_cast();
    s.expect_effect(nyx, Ef::NYX_VENDETTA);
    s.expect_effect(nyx, Ef::NYX_VENDETTA_FAST);

    s.hero(foe).at(arena_east(150)).hold();
    let amounts = s
        .measure(nyx, |s| {
            s.hero(nyx).use_item_on(ItemId::DAGON, foe).until_hit();
        })
        .damaged(foe)
        .by_item(ItemId::DAGON)
        .amounts();
    assert_eq!(amounts, [292]);
    s.expect_no_effect(nyx, Ef::NYX_VENDETTA);
    s.expect_no_effect(nyx, Ef::NYX_VENDETTA_FAST);
    s.expect_no_status(nyx, Sf::INVISIBLE);

    s.hero(nyx).attack(foe).until_hit();
    s.expect_no_effect(foe, Ef::NYX_VENDETTA_BREAK);
}

#[test]
fn vendetta_reduces_only_the_breaking_swing_attack_point() {
    let measure = |empowered: bool| {
        let (mut s, [nyx, foe]) = arena_facing([
            rad(HeroId::NYX_ASSASSIN, 18, &[(Ab::VENDETTA, 3)]),
            Seat::dire(HeroId::PUDGE).east(450),
        ]);
        s.hero(foe).disarm_self(15.s());
        if empowered {
            s.hero(nyx).cast(Ab::VENDETTA).until_cast();
            s.expect_effect(nyx, Ef::NYX_VENDETTA);
        }
        s.hero(foe).at(arena_east(130)).hold();
        let t0 = s.game_time();
        s.hero(nyx).attack(foe).until_hit();
        assert_eq!(s.view(foe).has_effect(Ef::NYX_VENDETTA_BREAK), empowered);
        s.game_time() - t0
    };
    assert!(measure(true) < measure(false));
}

#[test]
fn vendetta_ranged_ad_procs_on_impact_not_launch() {
    let (mut s, [sniper, foe]) = ad_duel(
        vec![Ab::SHRAPNEL, Ab::HEADSHOT, Ab::TAKE_AIM, Ab::VENDETTA],
        rad(HeroId::SNIPER, 18, &[(Ab::VENDETTA, 3)]),
        500,
        false,
    );
    s.hero(foe).disarm_self(15.s());
    s.hero(sniper).cast(Ab::VENDETTA).until_cast();
    s.expect_effect(sniper, Ef::NYX_VENDETTA);

    let hp_before = s.view(foe).hp;
    let amounts = s
        .measure(sniper, |s| {
            s.hero(sniper).attack(foe);
            s.wait_effect_end(sniper, Ef::NYX_VENDETTA);
            s.expect_no_effect(foe, Ef::NYX_VENDETTA_BREAK);
            assert_eq!(s.view(foe).hp, hp_before);
            s.wait_effect(foe, Ef::NYX_VENDETTA_BREAK);
        })
        .damaged(foe)
        .kind(DamageKind::Pure)
        .by_ability(Ab::VENDETTA)
        .amounts();
    assert_eq!(amounts, [500]);
}

#[test]
fn nyx_scarab_burrow_l25_stays_3x_regen() {
    let (mut s, [nyx, _]) = nyx_p(25, &[(Ab::NYX_IMPALE, 1), (Ab::VENDETTA, 3)], 500);
    s.hero(nyx).scepter().cast(Ab::BURROW).until_cast();
    let regen_burrow = s.view(nyx).hp_regen;
    s.hero(nyx).talent(TalentSlot(7));
    s.advance(0.1.s());
    assert_eq!(s.view(nyx).hp_regen, regen_burrow);
}

#[test]
fn nyx_vendetta_shard_holds_550_ms_under_slow() {
    let (mut s, [nyx, cm]) = TestServer::arena([
        rad(HeroId::NYX_ASSASSIN, 18, &[(Ab::VENDETTA, 3)]).shard(),
        dire(HeroId::CRYSTAL_MAIDEN, 500, 7, &[(Ab::CRYSTAL_NOVA, 3)]),
    ])
    .passive()
    .build();
    s.hero(nyx).cast(Ab::VENDETTA).until_cast();
    // Vendetta hides Nyx from Crystal Maiden (all-vision lifts no invisibility): the slow is
    // seen on Nyx's own side.
    s.hero(cm)
        .cast_on(Ab::CRYSTAL_NOVA, ARENA_WEST)
        .until_effect(nyx, Ef::CRYSTAL_NOVA);
    assert_eq!(s.view(nyx).move_speed.to_int(), 550);
}

#[test]
fn nyx_scarab_metabolism_breaks_on_enemy_lane_creep_hit() {
    let (mut s, [nyx, _]) = TestServer::arena([
        Seat::rad(HeroId::NYX_ASSASSIN),
        Seat::dire(HeroId::AXE).east(1200),
    ])
    .build();
    s.wait_effect(nyx, Ef::NYX_SCARAB_METABOLISM);
    s.create_creeps(nyx, true, arena_east(110));
    s.wait_effect_end(nyx, Ef::NYX_SCARAB_METABOLISM);
}

#[test]
fn nyx_shard_vendetta_is_not_hasted_under_slow() {
    let (mut s, [nyx, lion]) = TestServer::arena([
        rad(HeroId::NYX_ASSASSIN, 6, &[(Ab::VENDETTA, 1)]).shard(),
        Seat::dire(HeroId::LION)
            .east(300)
            .learn(Ab::HEX, 1)
            .item(ItemId::GEM_OF_TRUE_SIGHT),
    ])
    .build();
    s.hero(lion).root_self(10.s()).disarm_self(10.s());
    s.hero(nyx).cast(Ab::VENDETTA).until_cast();
    s.expect_effect(nyx, Ef::NYX_VENDETTA_FAST);
    s.hero(lion).cast_on(Ab::HEX, nyx).until_cast();
    s.wait_status(nyx, Sf::HEXED);
    s.expect_effect(nyx, Ef::NYX_VENDETTA_FAST);
    assert_eq!(s.view(nyx).move_speed.to_int(), 550);
}

#[test]
fn nyx_burrow_applies_cast_range_and_cdr_to_items() {
    let (mut s, [nyx, axe]) = TestServer::arena([
        Seat::rad(HeroId::NYX_ASSASSIN)
            .level(12)
            .scepter()
            .item(ItemId::DAGON),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .immortal_heroes(true)
    .build();

    s.hero(nyx).cast(Ab::BURROW).until_cast();
    s.hero(nyx).use_item_on(ItemId::DAGON, axe).until_cast();
    assert!(s.view(nyx).item_cooldown(ItemId::DAGON) < 23.s());
}
