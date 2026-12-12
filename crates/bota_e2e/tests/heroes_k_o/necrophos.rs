//! Necrophos (`npc_dota_hero_necrolyte`) Dota 7.42a end-to-end tests.

use std::time::Duration;

use bota_core::{NeutralKind, Talent, rules};
use bota_proto::{
    AbilityId as Ab, ControlKind, DamageKind, EffectId as Ef, EventKind, Fixed, HeroId, Inflictor,
    ItemId, ItemSlot, Order, RejectReason, RulePreset, StatusFlags as Sf, Target, Vec2,
};
use bota_testkit::{
    DurationExt, Seat, SeatHandle, TestServer, arena_east, arena_offset, assert_duration_approx,
    assert_fixed_near,
};

use crate::{arena_passive, dire, passive_vs_pudge, rad, wait_ab_hit};

fn necro_p(lvl: u8, skills: &[(Ab, u8)], dx: i32) -> (TestServer, [SeatHandle; 2]) {
    passive_vs_pudge(HeroId::NECROPHOS, lvl, skills, dx)
}

#[test]
fn necrophos_shard_unlocks_death_seeker() {
    let (mut s, [necro, _]) = necro_p(1, &[], 400);
    assert!(!s.view(necro).ability_bar().contains(&Ab::DEATH_SEEKER));
    s.hero(necro).shard();
    assert_eq!(s.view(necro).ability_level(Ab::DEATH_SEEKER), Some(1));
}

#[test]
fn death_pulse_damages_enemies_heals_self_and_allies_and_talents() {
    let (mut s, [necro, foe, ally]) = arena_passive([
        rad(HeroId::NECROPHOS, 15, &[(Ab::DEATH_PULSE, 4)]),
        Seat::dire(HeroId::PUDGE).east(300),
        Seat::rad(HeroId::SVEN).east(-250),
    ]);

    s.hero(foe).damage_on(necro, 350, DamageKind::Pure);
    s.hero(foe).damage_on(ally, 350, DamageKind::Pure);
    s.hero(ally).spell_immune(4.s());
    let (self_before, ally_before) = (s.view(necro).hp, s.view(ally).hp);

    let amounts = s
        .measure(necro, |s| {
            let mark = s.checkpoint();
            s.hero(necro).cast(Ab::DEATH_PULSE).until_cast();
            assert_eq!(s.view(necro).hp - self_before, 130);
            wait_ab_hit(s, necro, mark, foe, Ab::DEATH_PULSE, 1.5.s());
            s.wait_until(1.5.s(), "debuff-immune ally healed by ~130", |s| {
                s.view(ally).hp - ally_before >= 125
            });
        })
        .damaged(foe)
        .by_ability(Ab::DEATH_PULSE)
        .amounts();
    // L4 280 Magical through Pudge's 27% MR -> 205.
    assert_eq!(amounts, [205]);

    // L25 -2.5s CD talent (5.0s -> 2.5s) & L15 +60 heal talent (130 -> 190).
    s.hero(necro)
        .level(25)
        .talent(Talent::DeathPulseCooldown)
        .talent(Talent::DeathPulseHeal)
        .refresh_hero(true, true);
    s.hero(foe).damage_on(necro, 500, DamageKind::Pure);
    let hp_before = s.view(necro).hp;
    s.hero(necro).cast(Ab::DEATH_PULSE).until_cast();
    // On the 30 Hz tick grid the duration is exact.
    assert_duration_approx(
        s.view(necro).ability_cooldown_remaining(Ab::DEATH_PULSE),
        2500.ms(),
        0.ms(),
        "L25 talent reduces L4 Death Pulse CD to 2.5s",
    );
    assert_eq!(s.view(necro).hp - hp_before, 190);
}

#[test]
fn ghost_shroud_ethereal_restoration_amp_slow_aura_dispel_and_talents() {
    let (mut s, [necro, foe]) = necro_p(15, &[(Ab::DEATH_PULSE, 4), (Ab::GHOST_SHROUD, 4)], 400);
    let (base_mr, base_hp_regen, base_mp_regen) = {
        let v = s.view(necro);
        (v.magic_resist_bp(), v.hp_regen, v.mana_regen)
    };
    let foe_base_ms = s.view(foe).move_speed;
    // 12.5 basis points per intelligence, including fractional growth, rounded down.
    assert_eq!(
        base_mr,
        2500 + s
            .view(necro)
            .attributes
            .intelligence
            .mul_ratio(25, 2)
            .to_int()
    );

    s.hero(necro).cast(Ab::GHOST_SHROUD).until_cast();
    s.advance(0.1.s());
    {
        let v = s.view(necro);
        assert!(v.has_status(Sf::ETHEREAL));
        assert_eq!(v.magic_resist_bp(), 10000 - (10000 - base_mr) * 120 / 100);
        // Amplify the Q16.16 per-frame grant before projecting HP/s.
        assert_eq!(
            v.hp_regen,
            base_hp_regen
                .mul_ratio(1, 30)
                .scale_pct(175)
                .mul_ratio(30, 1)
        );
        assert!(v.mana_regen > base_mp_regen + base_mp_regen / Fixed::from_int(2));
    }
    // Fixed-point arithmetic gives the value exactly.
    assert_fixed_near(
        s.view(foe).move_speed,
        foe_base_ms.scale_pct(75),
        Fixed::ZERO,
        "Ghost Shroud -25% slow aura",
    );

    // L4 Death Pulse restores 130 * 1.75 = 227.5 under Ghost Shroud.
    s.hero(foe).damage_on(necro, 600, DamageKind::Pure);
    let before = s.view(necro).hp;
    s.hero(necro).cast(Ab::DEATH_PULSE).until_cast();
    assert_eq!(s.view(necro).hp - before, 130 * 175 / 100);

    // Basic dispel (Eul's Cyclone) removes Ghost Shroud.
    s.hero(foe)
        .item(ItemId::CYCLONE)
        .use_item_on(ItemId::CYCLONE, necro)
        .until_completed();
    s.expect_no_effect(necro, Ef::NECROPHOS_GHOST_SHROUD);
    s.wait_effect_end(necro, Ef::CYCLONE);

    // L10 -2.5s CD talent (16s -> 13.5s) & L15 +15% slow talent (25% -> 40%).
    let foe_ms_before_l15 = s.view(foe).move_speed;
    s.hero(necro)
        .talent(Talent::GhostShroudCooldown)
        .talent(Talent::GhostShroudSlow)
        .refresh_hero(true, true)
        .cast(Ab::GHOST_SHROUD)
        .until_cast();
    assert_eq!(
        s.view(necro).ability_cooldown_remaining(Ab::GHOST_SHROUD),
        13500.ms()
    );
    s.advance(0.1.s());
    // Fixed-point arithmetic gives the value exactly.
    assert_fixed_near(
        s.view(foe).move_speed,
        foe_ms_before_l15.scale_pct(60),
        Fixed::ZERO,
        "L15 Ghost Shroud slows by 40%",
    );
}

#[test]
fn heartstopper_aura_decays_hp_removal_pierces_bkb_ignores_ancients_breakable_and_scepter() {
    let (mut s, [necro, foe]) = necro_p(20, &[(Ab::HEARTSTOPPER_AURA, 4)], 600);
    s.hero(foe)
        .items(&[
            ItemId::BLINK_DAGGER,
            ItemId::VITALITY_BOOSTER,
            ItemId::VITALITY_BOOSTER,
        ])
        .root_self(20.s());
    let ancient = s.spawn_demo_neutral_at(necro, NeutralKind::BlackDragon, arena_offset(0, 300));
    let ancient_hp0 = s.unit_view(ancient).hp;

    s.activate_bkb(foe);
    let foe_hp0 = s.view(foe).hp;
    s.advance(1.5.s());
    assert!(s.view(foe).hp < foe_hp0);
    assert_eq!(s.unit_view(ancient).hp, ancient_hp0);
    assert_eq!(
        s.view(foe).item_cooldown(ItemId::BLINK_DAGGER),
        Duration::ZERO
    );
    s.wait_status_end(foe, Sf::DEBUFF_IMMUNE);

    // L20L talent adds 20% heal/regen reduction on enemies in aura.
    let regen_before = s.view(foe).hp_regen;
    s.hero(necro).talent(Talent::HeartstopperHealReduction);
    s.advance(0.15.s());
    assert!(s.view(foe).hp_regen < regen_before);

    // Break disables Heartstopper decay.
    s.break_passives(necro, 4.s());
    let hp_broken = s.view(foe).hp;
    s.advance(1.s());
    assert!(s.view(foe).hp >= hp_broken);
    s.wait_status_end(necro, Sf::BROKEN);

    // Scepter adds 45% of Necrophos's HP regen as bonus Heartstopper DPS (1.6s = 8 exact 0.2s ticks).
    let decay_1600 = |s: &mut TestServer| {
        s.hero(foe).refresh_hero(false, true);
        let hp0 = s.view(foe).hp;
        s.advance(1.6.s());
        hp0 - s.view(foe).hp
    };
    let loss_no_scep = decay_1600(&mut s);
    s.hero(necro)
        .scepter()
        .item(ItemId::HEART)
        .set_pools(50, 100);
    let loss_scep = decay_1600(&mut s);
    assert!(
        loss_scep > loss_no_scep + 20,
        "Scepter + Heart increases Heartstopper DPS ({loss_no_scep} -> {loss_scep})"
    );
}

#[test]
fn reapers_scythe_stuns_executes_credits_kill_and_grants_permanent_regen() {
    let (mut s, [necro, foe]) = necro_p(25, &[(Ab::REAPERS_SCYTHE, 3)], 400);
    s.hero(foe).item(ItemId::LINKENS_SPHERE);

    s.hero(necro).cast_on(Ab::REAPERS_SCYTHE, foe).until_cast();
    s.expect_no_effect(foe, Ef::NECROPHOS_REAPERS_SCYTHE);

    s.hero(necro)
        .talent(Talent::ReapersScytheDamage)
        .refresh_hero(true, true);
    s.hero(foe)
        .drop_item(ItemId::LINKENS_SPHERE, arena_east(500));
    let max_hp = s.view(foe).max_hp;
    s.hero(necro)
        .damage_on(foe, (max_hp * 2 / 3) as u16, DamageKind::Pure);
    let (base_hp_regen, base_mp_regen) = (s.view(necro).hp_regen, s.view(necro).mana_regen);

    s.hero(necro).cast_on(Ab::REAPERS_SCYTHE, foe).until_cast();
    s.expect_status(foe, Sf::STUNNED);
    // Scythe lasts 47 frames, which is 1.566 recurring seconds.
    assert_eq!(
        bota_e2e::frames(
            s.view(foe)
                .effect_duration(Ef::NECROPHOS_REAPERS_SCYTHE)
                .expect("Scythe duration")
        ),
        47
    );

    s.wait_death(foe);
    assert_eq!(s.player(necro).kills, 1);
    s.advance(9.s());
    // Scythe grants 3 HP and MP/s in thirty truncated grants.
    let grant = Fixed::from_ratio(3, 30).mul_ratio(30, 1);
    assert_eq!(s.view(necro).hp_regen - base_hp_regen, grant);
    assert_eq!(s.view(necro).mana_regen - base_mp_regen, grant);
}

#[test]
fn reapers_scythe_credits_necrophos_when_ally_finishes_target() {
    let (mut s, [necro, foe, ally]) = arena_passive([
        rad(HeroId::NECROPHOS, 18, &[(Ab::REAPERS_SCYTHE, 2)]),
        Seat::dire(HeroId::PUDGE).east(400),
        Seat::rad(HeroId::SVEN).east(200),
    ]);
    let base_hp_regen = s.view(necro).hp_regen;

    s.hero(necro).cast_on(Ab::REAPERS_SCYTHE, foe).until_cast();
    s.expect_effect(foe, Ef::NECROPHOS_REAPERS_SCYTHE);
    s.kill_credited(ally, foe);
    s.wait_death(foe);

    assert_eq!((s.player(necro).kills, s.player(ally).kills), (1, 0));
    s.advance(9.s());
    // Truncate the two HP/s per frame, then project a full second.
    assert_eq!(
        s.view(necro).hp_regen - base_hp_regen,
        Fixed::from_ratio(2, 30).mul_ratio(30, 1)
    );
}

#[test]
fn sadist_innate_grants_stacking_regen_on_kills_4x_on_hero_breakable_and_l10_duration() {
    let (mut s, [necro, foe]) = necro_p(10, &[], 400);
    let (base_hp, base_mp) = (s.view(necro).hp_regen, s.view(necro).mana_regen);
    let kill_kobold = |s: &mut TestServer, dy: i32| {
        let c = s.spawn_demo_neutral_at(necro, NeutralKind::Kobold, arena_offset(150, dy));
        s.kill_credited(necro, c);
        s.wait_gone(c);
    };

    // Kill neutral creep -> 1 Sadist stack (3.3 + 0.2*10 = 5.3 HP/s & MP/s).
    kill_kobold(&mut s, 0);
    let grant = |stacks| Fixed::from_ratio(53 * stacks, 10 * 30).mul_ratio(30, 1);
    assert_eq!(s.view(necro).hp_regen - base_hp, grant(1));
    assert_eq!(s.view(necro).mana_regen - base_mp, grant(1));

    // Kill enemy hero -> 4x Sadist stacks (total 5 -> 26.5 HP/s).
    s.kill_credited(necro, foe);
    s.wait_death(foe);
    assert_eq!(s.view(necro).hp_regen - base_hp, grant(5));

    // Break prevents gaining new stacks while keeping existing ones.
    s.break_passives(necro, 4.s());
    let hp_before_broken_kill = s.view(necro).hp_regen;
    kill_kobold(&mut s, 50);
    assert_eq!(s.view(necro).hp_regen, hp_before_broken_kill);

    // L10L talent extends Sadist duration from 8s to 10s.
    s.wait_status_end(necro, Sf::BROKEN);
    s.wait_effect_end(necro, Ef::NECROPHOS_SADIST_COUNTER);
    s.hero(necro).talent(Talent::SadistDuration);
    kill_kobold(&mut s, -50);
    // On the 30 Hz tick grid the duration is exact.
    assert_duration_approx(
        s.view(necro)
            .effect_duration(Ef::NECROPHOS_SADIST_COUNTER)
            .expect("Sadist stack"),
        10.s(),
        0.ms(),
        "L10L extends Sadist duration to 10s",
    );
}

#[test]
fn root_blocks_death_seeker_and_impact_emits_death_pulse_without_ethereal() {
    let (mut s, [necro, foe]) = necro_p(12, &[(Ab::DEATH_PULSE, 4)], 500);
    s.hero(necro).shard();

    s.hero(foe).control(necro, ControlKind::Root, 1.s());
    s.hero(necro)
        .try_cast_on(Ab::DEATH_SEEKER, foe)
        .expect_rejected(RejectReason::Disabled);
    s.wait_status_end(necro, Sf::ROOTED);

    assert_eq!(s.view(foe).magic_resist_bp(), 2700);
    let mark = s.checkpoint();
    s.hero(necro).cast_on(Ab::DEATH_SEEKER, foe);
    s.wait_status(necro, Sf::OUT_OF_GAME);
    s.expect_status(necro, Sf::INVULNERABLE);
    s.wait_status_end(necro, Sf::OUT_OF_GAME);

    // Dota 7.42a build 6997: the target stays corporeal and keeps its original resistance.
    s.expect_no_status(foe, Sf::ETHEREAL);
    assert_eq!(s.view(foe).magic_resist_bp(), 2700);
    wait_ab_hit(&mut s, necro, mark, foe, Ab::DEATH_PULSE, 1.s());
}

#[test]
fn spell_aoe_50_talent_widens_death_pulse_ghost_shroud_and_heartstopper() {
    let (mut s, [necro, foe]) = necro_p(
        20,
        &[
            (Ab::DEATH_PULSE, 4),
            (Ab::GHOST_SHROUD, 4),
            (Ab::HEARTSTOPPER_AURA, 4),
        ],
        560,
    );

    // At 560u: outside base 500u Death Pulse radius -> misses before L20R SpellAoe50.
    s.measure(necro, |s| {
        s.hero(necro).cast(Ab::DEATH_PULSE).until_cast();
        s.advance(1.6.s());
    })
    .damaged(foe)
    .by_ability(Ab::DEATH_PULSE)
    .assert_none();

    // At 760u: outside base 700u Heartstopper & Ghost Shroud radii.
    s.hero(foe).at(arena_east(760)).hold();
    s.hero(necro).cast(Ab::GHOST_SHROUD).until_cast();
    s.advance(0.15.s());
    s.expect_no_effect(foe, Ef::NECROPHOS_HEARTSTOPPER_AURA);
    assert_eq!(s.view(foe).move_speed, Fixed::from_int(280));

    // SpellAoe50 widens Death Pulse (550u), Ghost Shroud (750u), Heartstopper (750u).
    s.hero(necro)
        .talent(Talent::SpellAoe50)
        .refresh_hero(true, true)
        .cast(Ab::GHOST_SHROUD)
        .until_cast();
    s.advance(0.2.s());
    s.expect_effect(foe, Ef::NECROPHOS_HEARTSTOPPER_AURA);
    assert!(s.view(foe).move_speed < Fixed::from_int(280));

    s.hero(foe).at(arena_east(560)).hold();
    let mark = s.checkpoint();
    s.hero(necro).cast(Ab::DEATH_PULSE).until_cast();
    wait_ab_hit(&mut s, necro, mark, foe, Ab::DEATH_PULSE, 1.8.s());
}

#[test]
fn death_pulse_respects_fog_privacy() {
    let (mut s, [necro, foe, _]) = TestServer::arena([
        rad(HeroId::NECROPHOS, 7, &[(Ab::DEATH_PULSE, 4)]),
        Seat::dire(HeroId::PUDGE).east(3000),
        Seat::rad(HeroId::SVEN).east(200),
    ])
    .all_vision(false)
    .passive()
    .build();

    s.measure(foe, |s| {
        s.hero(necro).cast(Ab::DEATH_PULSE).until_cast();
        s.advance(1.s());
    })
    .assert_never(
        "Dire sees Death Pulse Landed for unseen Radiant units",
        |k| matches!(k, EventKind::Landed { .. }),
    );
}

#[test]
fn death_seeker_speed_is_1100_and_blocked_by_linkens() {
    assert_eq!(rules::DEATH_SEEKER_SPEED, 1100);
    assert_eq!(
        bota_core::ability_def(Ab::DEATH_SEEKER).unwrap().block,
        bota_core::BlockTiming::Impact
    );

    let (mut s, [necro, foe]) = necro_p(12, &[(Ab::DEATH_PULSE, 4)], 550);
    s.hero(necro).shard();
    s.hero(foe).item(ItemId::LINKENS_SPHERE);

    s.measure(necro, |s| {
        s.hero(necro).cast_on(Ab::DEATH_SEEKER, foe);
        s.wait_status(necro, Sf::OUT_OF_GAME);
        s.wait_status_end(necro, Sf::OUT_OF_GAME);
        s.advance(0.3.s());
    })
    .damaged(foe)
    .assert_none();
    s.expect_no_status(foe, Sf::ETHEREAL);
}

#[test]
fn death_seeker_is_not_reflected_by_lotus_orb() {
    let (mut s, [necro, foe]) = necro_p(12, &[(Ab::DEATH_PULSE, 4)], 450);
    s.hero(necro).shard();
    s.activate_lotus(foe);
    let necro_hp0 = s.view(necro).hp;
    s.hero(necro).cast_on(Ab::DEATH_SEEKER, foe);
    s.wait_status(necro, Sf::OUT_OF_GAME);
    s.wait_status_end(necro, Sf::OUT_OF_GAME);
    s.expect_no_status(necro, Sf::ETHEREAL);
    assert_eq!(s.view(necro).hp, necro_hp0);
    // Dota 7.42a build 6997: Death Seeker leaves the enemy corporeal on impact.
    s.expect_no_status(foe, Sf::ETHEREAL);
}

#[test]
fn reapers_scythe_credits_necrophos_and_grants_regen_on_linked_clone_death() {
    let (mut s, [necro, meepo, ally]) = arena_passive([
        rad(HeroId::NECROPHOS, 18, &[(Ab::REAPERS_SCYTHE, 2)]),
        dire(HeroId::MEEPO, 400, 4, &[(Ab::DIVIDED_WE_STAND, 1)]),
        Seat::rad(HeroId::SVEN).east(200),
    ]);

    let main_id = s.view(meepo).id;
    let is_clone = |u: &bota_proto::UnitView| u.hero == Some(HeroId::MEEPO) && u.id != main_id;
    s.wait_until(0.5.s(), "Meepo clone spawns", |s| {
        s.find_unit(meepo, is_clone).is_some()
    });
    let clone = s.require_unit(meepo, is_clone);
    s.unit(clone).at(arena_east(350)).hold();

    let base_regen = s.view(necro).hp_regen;
    s.hero(necro)
        .cast_on(Ab::REAPERS_SCYTHE, clone)
        .until_cast();
    s.expect_effect(clone, Ef::NECROPHOS_REAPERS_SCYTHE);

    s.kill_credited(ally, clone);
    s.wait_death(meepo);
    assert_eq!((s.player(necro).kills, s.player(ally).kills), (1, 0));
    s.advance(9.s());
    // Truncate the two HP/s per frame, then project a full second.
    assert_eq!(
        s.view(necro).hp_regen - base_regen,
        Fixed::from_ratio(2, 30).mul_ratio(30, 1)
    );
}

#[test]
fn heartstopper_aura_decays_at_eldwurms_edda_fifth_rank() {
    let measure_loss = |edda: bool| {
        let (mut s, [necro, foe]) = necro_p(10, &[(Ab::HEARTSTOPPER_AURA, 4)], 300);
        s.hero(foe).items(&[ItemId::HEART; 4]);
        if edda {
            s.hero(necro)
                .item(ItemId::ELDWURMS_EDDA)
                .consume_edda(Ab::HEARTSTOPPER_AURA);
            assert_eq!(s.view(necro).ability_level(Ab::HEARTSTOPPER_AURA), Some(5));
        }
        s.hero(foe).refresh_hero(false, true);
        s.measure(necro, |s| s.advance(2.s()))
            .damaged(foe)
            .by_ability(Ab::HEARTSTOPPER_AURA)
            .total()
    };
    let (r4, r5) = (measure_loss(false), measure_loss(true));
    assert!(r5 > r4, "rank 5 ({r5}) must beat rank 4 ({r4})");
}

#[test]
fn necrophos_death_seeker_lands_at_the_cast_position_of_a_moving_ally() {
    let (mut s, [necro, sven, _]) = TestServer::arena([
        Seat::rad(HeroId::NECROPHOS)
            .level(18)
            .max_abilities()
            .shard()
            .refresh(),
        Seat::rad(HeroId::SVEN).east(590),
        Seat::dire(HeroId::AXE).east(1200),
    ])
    .build();
    let cast_pos = s.view(sven).pos;
    let landed = s
        .measure(necro, |s| {
            s.hero(necro)
                .cast_on(Ab::DEATH_SEEKER, sven)
                .until_cast_within(1.s());
            s.hero(sven).at(cast_pos + Vec2::from_ints(0, 480));
            s.advance(2.2.s());
        })
        .all()
        .find_map(|e| match e.kind {
            EventKind::Landed {
                at,
                inflictor: Inflictor::Ability(Ab::DEATH_SEEKER),
                ..
            } => Some(at),
            _ => None,
        })
        .expect("Death Seeker landed");
    assert!(landed.within(cast_pos, rules::units(80)));
}

#[test]
fn necrophos_reapers_scythe_does_not_cancel_debuff_immune_channel() {
    let (mut s, [necro, axe]) = TestServer::arena([
        rad(HeroId::NECROPHOS, 6, &[(Ab::REAPERS_SCYTHE, 1)]),
        Seat::dire(HeroId::AXE).east(300),
    ])
    .passive()
    .build();

    s.activate_bkb(axe);
    s.hero(axe).refresh_hero(true, false).order(Order::Use {
        slot: ItemSlot::TOWN_PORTAL,
        target: Target::None,
    });
    s.wait_status(axe, Sf::CHANNELLING);

    s.hero(necro)
        .face_toward(axe)
        .cast_on(Ab::REAPERS_SCYTHE, axe)
        .until_cast();
    s.advance(0.85.s());
    s.expect_status(axe, Sf::CHANNELLING);
}

#[test]
fn necrophos_death_pulse_ignores_invisible_enemies() {
    let (mut s, [necro, bh]) = TestServer::arena([
        rad(HeroId::NECROPHOS, 15, &[(Ab::DEATH_PULSE, 4)]),
        dire(HeroId::BOUNTY_HUNTER, 220, 15, &[(Ab::SHADOW_WALK, 4)]),
    ])
    .preset(RulePreset::SoloMid)
    .immortal_heroes(true)
    .with_fog()
    .build();

    s.hero(bh).cast(Ab::SHADOW_WALK).until_cast();
    s.wait_status(bh, Sf::INVISIBLE);

    let hp_before = s.view(bh).hp;
    s.hero(necro).cast(Ab::DEATH_PULSE).until_cast();
    s.advance(1.5.s());
    assert_eq!(s.view(bh).hp, hp_before);
}

#[test]
fn necrophos_reapers_scythe_stun_ignores_status_resistance() {
    let (mut s, [necro, axe]) = TestServer::arena([
        rad(HeroId::NECROPHOS, 12, &[(Ab::REAPERS_SCYTHE, 2)]),
        dire(HeroId::AXE, 250, 15, &[]).items([ItemId::SANGE_AND_YASHA; 2]),
    ])
    .immortal_heroes(true)
    .build();

    s.hero(necro).cast_on(Ab::REAPERS_SCYTHE, axe);
    s.wait_status(axe, Sf::STUNNED);
    let t0 = s.game_time();
    s.wait_status_end(axe, Sf::STUNNED);
    assert!(s.game_time() - t0 >= 1430.ms());
}
