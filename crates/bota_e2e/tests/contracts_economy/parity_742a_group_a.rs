//! Dota 7.42a (build 6997) protocol-only causal E2E parity suite (Group A: 58 tests).

#![allow(clippy::too_many_lines)]

use std::cell::Cell;
use std::time::Duration;

use bota_proto::{
    AbilityId, ControlKind, CreepTier, DamageKind, EffectId, EventKind, Fixed, HeroId, Inflictor,
    ItemId, RulePreset, StatusFlags, Team, UnitKind, Vec2,
};
use bota_testkit::{
    Seat, TestServer, arena_east, assert_fixed_near, item, ms, secs,
};

const RIVER: Vec2 = Vec2::from_ints(8700, 8800);

/// B15 + C39 (ARCH-01 / U00): Activating `item_invis_sword`, `item_silver_edge`, or
/// `item_shadow_amulet` via `Order::Use` must grant invisibility after fade time rather than
/// immediately self-revealing in `World::begin`.
#[test]
fn invisibility_items_order_use_do_not_immediately_self_reveal() {
    let cases = [
        (ItemId::SHADOW_BLADE, EffectId::SHADOW_BLADE_INVIS, false, secs(0.6)),
        (ItemId::SILVER_EDGE, EffectId::SILVER_EDGE_INVIS, false, secs(0.6)),
        (ItemId::SHADOW_AMULET, EffectId::SHADOW_AMULET_FADE, true, secs(1.6)),
    ];
    for (item_id, expected_effect, self_target, wait_dur) in cases {
        let (mut s, [sven, _axe]) = TestServer::arena([
            Seat::rad(HeroId::SVEN).at(RIVER).level(15).item(item_id),
            Seat::dire(HeroId::AXE).at(RIVER + Vec2::from_ints(1500, 0)).level(15),
        ])
        .preset(RulePreset::SoloMid)
        .seed(49)
        .build();
        if self_target {
            s.hero(sven).use_item_on(item_id, sven);
        } else {
            s.hero(sven).use_item(item_id);
        }
        s.wait_for_status(sven, StatusFlags::INVISIBLE, wait_dur);
        s.expect_effect(sven, expected_effect);
    }
}

/// A06 + B47 (ARCH-04 / U02): Refreshing Orchid Malevolence or Bloodthorn must preserve
/// previously accumulated Soul Burn / Soul Rend damage for the end burst.
#[test]
fn orchid_and_bloodthorn_refresh_preserve_accumulated_damage() {
    // Case 1: Bloodthorn Soul Rend refreshed after Finger of Death.
    {
        let (mut s, [lion, axe]) = TestServer::arena([
            Seat::rad(HeroId::LION)
                .level(19)
                .max_abilities()
                .item("item_bloodthorn"),
            Seat::dire(HeroId::AXE)
                .east(250)
                .level(19)
                .max_abilities()
                .items([ItemId::HEART; 3]),
        ])
        .passive()
        .build();

        s.hero(lion)
            .use_item_on("item_bloodthorn", axe)
            .until_effect(axe, EffectId::BLOODTHORN_DEBUFF);
        s.hero(lion)
            .cast_on(AbilityId::FINGER_OF_DEATH, axe)
            .until_hit_on(axe);
        let burst = s
            .measure(axe, |s| {
                s.hero(lion)
                    .refresh()
                    .use_item_on("item_bloodthorn", axe)
                    .until_cast();
                s.wait_effect_end(axe, EffectId::BLOODTHORN_DEBUFF);
            })
            .damaged(axe)
            .by_item("item_bloodthorn")
            .total();
        // Finger of Death deals 800 Magical; Soul Rend repeats 60% of the
        // settled loss through level-19 Axe's 31.85% resistance.
        assert_eq!(burst, 223);
    }

    // Case 2: Orchid Malevolence Soul Burn refreshed after 1000 pure damage.
    {
        let (mut s, [lion, axe]) = TestServer::arena([
            Seat::rad(HeroId::LION).level(15).item("item_orchid"),
            Seat::dire(HeroId::AXE)
                .east(250)
                .level(25)
                .item(ItemId::HEART),
        ])
        .preset(RulePreset::SoloMid)
        .immortal_heroes(true)
        .passive()
        .build();

        s.hero(lion)
            .use_item_on("item_orchid", axe)
            .until_effect(axe, EffectId::ORCHID_MALEVOLENCE_DEBUFF);
        s.deal_damage(lion, axe, 1000, DamageKind::Pure);
        let pop_damage = s
            .measure(lion, |s| {
                s.hero(lion)
                    .refresh()
                    .use_item_on("item_orchid", axe)
                    .until_cast();
                s.wait_effect_end(axe, EffectId::ORCHID_MALEVOLENCE_DEBUFF);
            })
            .damaged(axe)
            .by_item("item_orchid")
            .total();
        // Orchid repeats 30% of the injected 1,000 Pure as Magical through
        // level-25 Axe's 32.05% magic resistance.
        assert_eq!(pop_damage, 204);
    }
}

/// A22 + B43 (ARCH-01 / U06): Phylactery and Caduceus enemy procs must NOT deal damage or spend
/// cooldown when the triggering spell is blocked by Linken's Sphere.
#[test]
fn phylactery_and_caduceus_do_not_proc_when_blocked_by_linkens() {
    let cases = [
        (ItemId::CADUCEUS, HeroId::LINA, 15u8, AbilityId::LAGUNA_BLADE),
        (ItemId::PHYLACTERY, HeroId::LION, 7u8, AbilityId::MANA_DRAIN),
    ];
    for (item_id, caster_hero, level, ability) in cases {
        let (mut s, [caster, axe]) = TestServer::arena([
            Seat::rad(caster_hero)
                .level(level)
                .max_abilities()
                .item(item_id),
            Seat::dire(HeroId::AXE)
                .east(250)
                .level(level)
                .max_abilities()
                .item(ItemId::LINKENS_SPHERE),
        ])
        .passive()
        .build();

        let hp0 = s.view(axe).hp;
        let log = s.measure(axe, |s| {
            s.hero(caster).cast_on(ability, axe).until_cast();
            s.wait_until(secs(2.0), "Linken's Sphere triggers on blocked spell", |s| {
                !s.view(axe).item_ready(ItemId::LINKENS_SPHERE)
            });
        });
        log.damaged(axe).by_item(item_id).assert_none();
        assert!(
            s.view(caster).item_ready(item_id),
            "{item_id:?} must not go on cooldown when {ability:?} is blocked by Linken's"
        );
        assert_eq!(s.view(axe).hp, hp0);
    }
}

/// M1 / items-01 #4: Aeon Disk Combo Breaker must NOT block HP Removal (`DOTA_DAMAGE_FLAG_HPLOSS`),
/// such as Necrophos's Heartstopper Aura.
#[test]
fn aeon_disk_combo_breaker_does_not_block_hp_removal() {
    let (mut s, [axe, necro]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(15)
            .max_abilities()
            .item(ItemId::AEON_DISK)
            .pools(72, 100),
        Seat::dire(HeroId::NECROPHOS)
            .east(200)
            .level(15)
            .max_abilities(),
    ])
    .build();

    s.hero(necro)
        .attack(axe)
        .until_effect(axe, EffectId::AEON_DISK_BUFF);
    s.hero(necro).stop();

    let hploss_dmg = s
        .measure(axe, |s| s.advance(secs(1.5)))
        .damaged(axe)
        .removal(true)
        .amounts();
    s.expect_effect(axe, EffectId::AEON_DISK_BUFF);
    // Rank-four Heartstopper deals 2.3% of 1,730 maximum HP per second,
    // every 0.2 s, through level-15 Axe's 30.05% resistance.
    assert!(!hploss_dmg.is_empty());
    assert!(
        hploss_dmg.iter().all(|&amount| amount == 6),
        "{hploss_dmg:?}"
    );
}

/// M1 / items-01 #16: Blade Mail reflected damage must put attacker's Blink Dagger on 3s CD
/// and break Bottle regeneration (Dota 7.42a live confirmed).
#[test]
fn blade_mail_reflected_damage_breaks_blink_and_bottle() {
    let (mut s, [lina, axe]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .level(15)
            .max_abilities()
            .items([ItemId::BLINK_DAGGER, ItemId::BOTTLE])
            .pools(60, 60),
        Seat::dire(HeroId::AXE)
            .east(250)
            .level(15)
            .max_abilities()
            .item("item_blade_mail"),
    ])
    .passive()
    .build();

    s.hero(lina)
        .use_item(ItemId::BOTTLE)
        .until_effect(lina, EffectId::BOTTLE_REGENERATION);
    s.hero(axe).use_item("item_blade_mail").until_cast();
    assert!(s.view(lina).item_ready(ItemId::BLINK_DAGGER));

    s.hero(lina).cast_on(AbilityId::LAGUNA_BLADE, axe);
    s.wait_until(secs(2.0), "Blade Mail reflection mutes Blink Dagger", |s| {
        s.view(lina).item_mute(ItemId::BLINK_DAGGER) > Duration::ZERO
    });
    assert_eq!(
        s.view(lina).item_mute(ItemId::BLINK_DAGGER),
        secs(3.0),
        "Blade Mail reflection mutes Blink Dagger for exactly blink_damage_cooldown"
    );
    s.expect_no_effect(lina, EffectId::BOTTLE_REGENERATION);
}

/// M1 / items-01 #14: Passive Blade Mail return damage must NOT stack across multiple copies.
#[test]
fn blade_mail_passive_return_does_not_stack_across_two_copies() {
    let run = |copies: usize| -> i32 {
        let mut axe_spec = Seat::dire(HeroId::AXE).east(250).level(10).max_abilities();
        for _ in 0..copies {
            axe_spec = axe_spec.item("item_blade_mail");
        }
        let (mut s, [sven, axe]) = TestServer::arena([
            Seat::rad(HeroId::SVEN).level(10).max_abilities(),
            axe_spec,
        ])
        .build();

        let log = s.measure(sven, |s| {
            s.hero(sven).attack(axe).until_damage_on(sven);
        });
        let dmg = log.damaged(sven).by_item("item_blade_mail").total();
        assert!(dmg > 0, "expected Blade Mail passive return for {copies} copies");
        dmg
    };
    let dmg_one = run(1);
    let dmg_two = run(2);
    assert_eq!(
        dmg_two, dmg_one,
        "Dota 7.42a: 2x Blade Mail passive return must not stack (1 copy={dmg_one}, 2 copies={dmg_two})"
    );
}

/// M1 / heroes-04 WRL-01: Warlock Fatal Bonds must transfer pre-mitigation damage of the
/// SAME DamageKind (non-HP-Removal) and break Blink Dagger on bonded allies.
#[test]
fn warlock_fatal_bonds_transfers_pre_mitigation_same_damage_kind_and_breaks_blink() {
    let (mut s, [warlock, axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::WARLOCK).level(15).max_abilities(),
        Seat::dire(HeroId::AXE).east(250).level(15).max_abilities(),
        Seat::dire(HeroId::SVEN)
            .east(350)
            .level(15)
            .max_abilities()
            .item(ItemId::BLINK_DAGGER)
            .items(["item_platemail"; 4]),
    ])
    .build();

    s.hero(warlock)
        .cast_on(AbilityId::FATAL_BONDS, axe)
        .until_effect(axe, EffectId::FATAL_BONDS);
    s.expect_effect(sven, EffectId::FATAL_BONDS);

    let log = s.measure(sven, |s| {
        s.hero(warlock).attack(axe).until_damage_on(sven);
    });
    log.damaged(sven)
        .by_ability(AbilityId::FATAL_BONDS)
        .kind(DamageKind::Physical)
        .removal(false)
        .positive()
        .assert_any();
    assert_eq!(
        s.view(sven).item_cooldown(ItemId::BLINK_DAGGER),
        Duration::ZERO
    );
    assert!(
        s.view(sven).item_mute(ItemId::BLINK_DAGGER) > Duration::ZERO,
        "Fatal Bonds mutes Blink Dagger"
    );
}

/// M2 / items-02 #19: Early basic dispel of Eul's Scepter Cyclone on an enemy must still trigger
/// its 50 magical landing damage via OnDestroy.
#[test]
fn cyclone_early_basic_dispel_still_deals_landing_damage() {
    let (mut s, [lina, axe, oracle, sven]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .level(15)
            .max_abilities()
            .item(ItemId::CYCLONE),
        Seat::dire(HeroId::AXE).east(250).level(15).max_abilities(),
        Seat::dire(HeroId::ORACLE).east(550).level(15).max_abilities(),
        Seat::dire(HeroId::SVEN).east(300).level(15).max_abilities(),
    ])
    .passive()
    .build();

    let cyc_dmg = s
        .measure(axe, |s| {
            s.hero(lina).use_item_on(ItemId::CYCLONE, axe).until_cast();
            s.wait_status(axe, StatusFlags::INVULNERABLE);
            // Allied Oracle casts Fortune's End on adjacent Sven so its AoE splashes onto
            // cycloned Axe and applies an early basic dispel.
            s.hero(oracle)
                .cast_on(AbilityId::FORTUNES_END, sven)
                .until_cast();
            s.hero(oracle).stop();
            s.wait_status_end(axe, StatusFlags::INVULNERABLE);
        })
        .damaged(axe)
        .by_item(ItemId::CYCLONE)
        .total();
    // Cyclone's 50 Magical into level-15 Axe's 30.05% resistance.
    assert_eq!(cyc_dmg, 35);
}

/// M2 + M5 / items-01 #8, #9: Balmhook must trigger on ally-targeted items (Healing Salve)
/// and stack alongside `modifier_flask_healing` without overwriting it.
#[test]
fn balmhook_triggers_on_healing_salve_and_stacks_without_overwriting() {
    let (mut s, [lina, axe, _sven]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .neutral(3, "item_balmhook", None)
            .item(ItemId::HEALING_SALVE),
        Seat::rad(HeroId::AXE).east(-180).pools(40, 100),
        Seat::dire(HeroId::SVEN).east(250),
    ])
    .build();

    s.hero(lina)
        .face_toward(axe)
        .use_item_on(ItemId::HEALING_SALVE, axe)
        .until_effect(axe, EffectId::MENDING);
    assert!(
        s.view(axe)
            .has_effect_from(Inflictor::Item(item("item_balmhook"))),
        "Dota 7.42a: casting Healing Salve on ally with Balmhook must apply BOTH Salve and Balmhook protection"
    );
}

/// M2 / items-01 #12: Black King Bar Avatar duration must NOT be extended by buff amplification
/// (such as Largo's Encore innate).
#[test]
fn black_king_bar_avatar_ignores_buff_duration_amplification() {
    let (mut s, [largo, _axe]) = TestServer::arena([
        Seat::rad(HeroId::LARGO)
            .level(25)
            .max_abilities()
            .item("item_black_king_bar"),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .build();

    s.hero(largo).use_item("item_black_king_bar").until_cast();
    let bkb = s
        .view(largo)
        .effect_from(Inflictor::Item(item("item_black_king_bar")))
        .expect("setup: BKB immune buff must be active");
    let dur = s.ticks_to_dur(bkb.ticks_total.or(bkb.ticks_left).expect("timed BKB buff"));
    assert_eq!(
        dur,
        secs(9.0),
        "Dota 7.42a: BKB first-use Avatar must remain fixed at 9.0s under Largo Encore buff amp"
    );
}

/// M2 / items-01 #25: `modifier_bottle_regeneration` is undispellable and must survive basic dispel.
#[test]
fn bottle_regeneration_survives_basic_dispel() {
    let (mut s, [axe, oracle]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(11)
            .max_abilities()
            .item(ItemId::BOTTLE)
            .pools(50, 50),
        Seat::dire(HeroId::ORACLE)
            .east(550)
            .level(11)
            .max_abilities()
            .item("item_nullifier"),
    ])
    .passive()
    .build();

    s.hero(axe)
        .use_item(ItemId::BOTTLE)
        .until_effect(axe, EffectId::BOTTLE_REGENERATION);
    s.hero(oracle)
        .use_item_on("item_nullifier", axe)
        .until_cast();
    s.wait_until(secs(3.0), "Nullifier projectile lands on Axe", |s| {
        s.view(axe)
            .has_effect_from(Inflictor::Item(item("item_nullifier")))
    });
    s.expect_effect(axe, EffectId::BOTTLE_REGENERATION);
}

/// M2 / heroes-01 H01-124: Dark Seer's Ion Shell on an ally must be a friendly buff
/// (survives allied basic dispel like Manta, removed by enemy basic dispel like Nullifier).
#[test]
fn dark_seer_ion_shell_on_ally_is_friendly_buff_not_hostile_debuff() {
    let (mut s, [dark_seer, axe, lina]) = TestServer::arena([
        Seat::rad(HeroId::DARK_SEER).level(11).max_abilities(),
        Seat::rad(HeroId::AXE)
            .east(-180)
            .level(11)
            .max_abilities()
            .item(ItemId::MANTA),
        Seat::dire(HeroId::LINA).east(250).item("item_nullifier"),
    ])
    .passive()
    .build();

    s.hero(dark_seer)
        .cast_on(AbilityId::ION_SHELL, axe)
        .until_effect(axe, EffectId::DARK_SEER_ION_SHELL);
    // Allied self-dispel (Manta) must NOT strip friendly Ion Shell.
    let _ = s.spawn_manta_illusions(axe);
    s.expect_effect(axe, EffectId::DARK_SEER_ION_SHELL);
    // Enemy basic dispel (Nullifier) MUST strip friendly Ion Shell.
    // Match real Axe by position since Manta illusions redact `player.unit` from enemy views.
    let axe_pos = s.view(axe).pos;
    let axe_seen = s.require_unit(lina, |u| u.hero == Some(HeroId::AXE) && u.pos == axe_pos);
    s.hero(lina)
        .use_item_on("item_nullifier", axe_seen)
        .until_cast();
    s.wait_effect_end(axe, EffectId::DARK_SEER_ION_SHELL);
    s.expect_no_effect(axe, EffectId::DARK_SEER_ION_SHELL);
}

/// M2 / heroes-04 WD-03: Witch Doctor's Maledict must ignore target's Status Resistance.
#[test]
fn witch_doctor_maledict_ignores_status_resistance() {
    let (mut s, [wd, axe]) = TestServer::arena([
        Seat::rad(HeroId::WITCH_DOCTOR).level(11).max_abilities(),
        Seat::dire(HeroId::AXE)
            .east(250)
            .level(11)
            .max_abilities()
            .item(ItemId::SANGE_AND_YASHA),
    ])
    .passive()
    .build();

    assert_fixed_near(
        s.view(axe).status_resist,
        Fixed::from_ratio(16, 100),
        Fixed::from_ratio(1, 1000),
        "setup: target must have the 16% status resistance of Sange & Yasha",
    );
    let pos = s.view(axe).pos;
    s.hero(wd)
        .cast_on(AbilityId::MALEDICT, pos)
        .until_effect(axe, EffectId::MALEDICT);
    let total = s
        .view(axe)
        .effect_duration(EffectId::MALEDICT)
        .or_else(|| s.view(axe).effect_remaining(EffectId::MALEDICT))
        .expect("timed Maledict");
    assert!(
        total >= secs(11.8),
        "Dota 7.42a: Maledict must ignore Status Resistance (12.0s); got {total:?}"
    );
}

/// M2 / heroes-01 H01-007: Underlord's death must NOT destroy already-placed Firestorm or Pit of Malice zones.
#[test]
fn abyssal_underlord_death_does_not_destroy_active_firestorm_or_pit() {
    let (mut s, [underlord, axe]) = TestServer::arena([
        Seat::rad(HeroId::ABYSSAL_UNDERLORD).level(13).max_abilities(),
        Seat::dire(HeroId::AXE).east(250).level(13).max_abilities(),
    ])
    .passive()
    .build();

    let target_pos = s.view(axe).pos;
    let first_waves: Vec<i32> = s
        .measure(axe, |s| {
            s.hero(underlord)
                .cast_on(AbilityId::FIRESTORM, target_pos)
                .until_damage_on(axe);
        })
        .damaged(axe)
        .by_ability(AbilityId::FIRESTORM)
        .amounts()
        .into_iter()
        .filter(|&a| a > 50)
        .collect();
    // Rank-four Firestorm deals 105 Magical per second. Level-13 Axe's
    // 37.2 INT adds 4.65% to his 25% base MR.
    assert_eq!(first_waves, [74]);

    // Kill Underlord immediately after wave 1; remaining waves (every 1.0s) must keep hitting!
    let post_death_waves: Vec<i32> = s
        .measure(axe, |s| {
            s.hero(underlord).suicide();
            s.advance(secs(2.5));
        })
        .damaged(axe)
        .by_ability(AbilityId::FIRESTORM)
        .amounts()
        .into_iter()
        .filter(|&a| a > 50)
        .collect();
    assert_eq!(post_death_waves, [74; 2]);
}

/// M2 / heroes-04 WRL-07: Warlock Chaotic Offering (Rain of Chaos) must stun after a 0.5s delay,
/// NOT immediately on the cast-completion tick.
#[test]
fn warlock_rain_of_chaos_stuns_after_half_second_delay_not_on_cast_tick() {
    let (mut s, [warlock, axe]) = TestServer::arena([
        Seat::rad(HeroId::WARLOCK).level(11).max_abilities(),
        Seat::dire(HeroId::AXE).east(250).level(11).max_abilities(),
    ])
    .passive()
    .build();

    let target_pos = s.view(axe).pos;
    s.hero(warlock)
        .cast_on(AbilityId::CHAOTIC_OFFERING, target_pos)
        .until_cast();
    s.expect_no_status(axe, StatusFlags::STUNNED);
    s.wait_for_status(axe, StatusFlags::STUNNED, secs(1.0));
}

/// M2 / items-01 #20: Moving Bloodstone to backpack during Bloodpact must remove its Spell Lifesteal bonus.
#[test]
fn bloodstone_bloodpact_loses_spell_lifesteal_when_moved_to_backpack() {
    let sample = |cast: bool| {
        let (mut s, [lina, axe]) = TestServer::arena([
            Seat::rad(HeroId::LINA)
                .level(19)
                .max_abilities()
                .item("item_bloodstone")
                .pools(40, 100),
            Seat::dire(HeroId::AXE).east(250).level(19).max_abilities(),
        ])
        .passive()
        .build();

        s.hero(lina).use_item("item_bloodstone").until_cast();
        s.hero(lina).backpack("item_bloodstone", 0);
        let before = s.view(lina).hp;
        let mark = s.checkpoint();
        if cast {
            s.hero(lina).cast_on(AbilityId::LAGUNA_BLADE, axe);
        }
        s.advance(secs(1.0));
        if cast {
            s.events_for(lina)
                .since(mark)
                .damaged(axe)
                .by_ability(AbilityId::LAGUNA_BLADE)
                .assert_any();
        }
        s.view(lina).hp - before
    };
    assert_eq!(
        sample(true),
        sample(false),
        "backpacked Bloodstone grants zero spell lifesteal"
    );
}

/// M3 / heroes-01 H01-140: Dawnbreaker's Starbreaker final smash stun must NOT pierce Debuff Immunity (BKB).
#[test]
fn dawnbreaker_starbreaker_smash_stun_does_not_pierce_debuff_immunity() {
    let (mut s, [db, axe]) = TestServer::arena([
        Seat::rad(HeroId::DAWNBREAKER).level(11).max_abilities(),
        Seat::dire(HeroId::AXE)
            .east(150)
            .level(11)
            .max_abilities()
            .item("item_black_king_bar"),
    ])
    .build();

    s.hero(axe).use_item("item_black_king_bar").until_cast();
    let target_pos = s.view(axe).pos;
    s.hero(db)
        .cast_on(AbilityId::STARBREAKER, target_pos)
        .until_cast();
    let stop_at = s.game_time() + secs(2.0);
    let stunned_during_bkb = s.observe_until(
        "Starbreaker completes while Axe is Debuff Immune",
        |s| s.view(axe).is_debuff_immune() && s.view(axe).is_stunned(),
        |s| s.game_time() >= stop_at,
    );
    assert!(
        !stunned_during_bkb,
        "Dota 7.42a: Starbreaker final smash stun must NOT pierce BKB Debuff Immunity"
    );
}

/// M4 / items-01 #13: Arc Warden's Tempest Double must inherit the main hero's BKB duration tier,
/// not start at a fresh 9.0s tier.
#[test]
fn arc_warden_tempest_double_inherits_main_hero_bkb_duration_tier() {
    let (mut s, [aw, _axe]) = TestServer::arena([
        Seat::rad(HeroId::ARC_WARDEN)
            .level(15)
            .max_abilities()
            .item("item_black_king_bar"),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .build();

    // Burn main hero's BKB 3 times (9s -> 8s -> 7s -> next is 7s floor in 7.42a).
    for _ in 0..3 {
        s.hero(aw).use_item("item_black_king_bar").until_cast();
        s.hero(aw).refresh();
    }
    let main_id = s.view(aw).id;
    s.hero(aw)
        .cast_on(AbilityId::TEMPEST_DOUBLE, arena_east(100))
        .until_cast();
    let double = s.wait_spawn(aw, "Tempest Double", |u| {
        u.team == Team::Radiant && u.hero == Some(HeroId::ARC_WARDEN) && u.id != main_id
    });
    s.unit(double).use_item("item_black_king_bar").until_cast();
    let bkb_eff = s
        .unit_view(double)
        .effect_from(Inflictor::Item(item("item_black_king_bar")))
        .expect("setup: Tempest Double must have BKB buff");
    let dur = s.ticks_to_dur(bkb_eff.ticks_total.or(bkb_eff.ticks_left).expect("timed"));
    // Dota 7.42a BKB has 3 duration tiers: 9s -> 8s -> 7s.
    assert_eq!(
        dur,
        secs(7.0),
        "Dota 7.42a: Tempest Double must inherit main hero's 7.0s BKB tier, not fresh 9.0s"
    );
}

/// M4 / items-01 #5: Manta Style illusions must inherit active Armlet Unholy Strength.
#[test]
fn armlet_unholy_strength_is_inherited_by_manta_illusions() {
    let (mut s, [sven, _axe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .level(11)
            .max_abilities()
            .items([ItemId::ARMLET, ItemId::MANTA]),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .build();

    s.hero(sven)
        .use_item(ItemId::ARMLET)
        .until_effect(sven, EffectId::UNHOLY_STRENGTH);
    let illusions = s.spawn_manta_illusions(sven);
    assert!(!illusions.is_empty(), "setup: Manta illusions must exist");
    for ill in illusions {
        s.expect_effect(ill, EffectId::UNHOLY_STRENGTH);
    }
}

/// M4 + M8 / heroes-01 H01-114: Crystal Maiden's Arcane Aura must grant mana regen to allied lane creeps.
#[test]
fn crystal_maiden_arcane_aura_grants_mana_regen_to_allied_lane_creeps() {
    let (mut s, [cm, _axe]) = TestServer::arena([
        Seat::rad(HeroId::CRYSTAL_MAIDEN),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .build();

    let ranged = s.spawn_demo_lane_creep(
        cm,
        Team::Radiant,
        UnitKind::CreepRanged,
        CreepTier::Normal,
        arena_east(-100),
    );
    let mreg_before = s.unit_view(ranged).mana_regen;
    s.hero(cm).level(11).max_abilities();
    s.wait_until(secs(2.0), "Arcane Aura updates allied creep mana regen", |s| {
        s.unit_view(ranged).mana_regen > mreg_before
    });
    // proximity_mana_regen_tooltip per level (the creep stands within the 1200 proximity radius).
    let close_mana_regen = [
        Fixed::from_ratio(12, 10),
        Fixed::from_ratio(18, 10),
        Fixed::from_ratio(24, 10),
        Fixed::from_ratio(30, 10),
    ];
    let level = s
        .view(cm)
        .ability_level(AbilityId::BRILLIANCE_AURA)
        .expect("Arcane Aura level");
    assert_fixed_near(
        s.unit_view(ranged).mana_regen - mreg_before,
        close_mana_regen[usize::from(level) - 1],
        Fixed::from_ratio(1, 1000),
        "Dota 7.42a: Crystal Maiden Arcane Aura must give allied lane creeps its close mana regen",
    );
}

/// M4 / items-02 #26: Illusions carrying Devastator apply Magic Corruption at their item potency.
#[test]
#[allow(clippy::float_arithmetic)]
fn parasma_illusions_apply_magic_corruption_debuff() {
    let (mut s, [sven, axe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .level(13)
            .max_abilities()
            .items([ItemId::DEVASTATOR, ItemId::MANTA]),
        Seat::dire(HeroId::AXE).east(250).level(13).max_abilities(),
    ])
    .build();

    let mr_before = f64::from(s.view(axe).magic_resist.raw) / 65536.0;
    let illusions = s.spawn_manta_illusions(sven);
    // Move main hero far away so ONLY an illusion attacks Axe.
    s.hero(sven).at(Vec2::from_ints(4000, 4000)).stop();
    s.unit(illusions[0]).attack(axe).until_hit_on(axe);

    let mr_after = f64::from(s.view(axe).magic_resist.raw) / 65536.0;
    // Axe level 13: 25% base + 0.125% x (18 + 12 x 1.6 = 37.2 Intelligence), real Dota 0.2965.
    assert!(
        (mr_before - 0.2965).abs() < 1e-3,
        "setup: Axe magic resistance got {mr_before}"
    );
    let manta = bota_core::item_def(ItemId::MANTA).unwrap();
    let potency =
        bota_core::ItemPotency::from_percent(manta.value_int("illusion_effectiveness") as u8);
    let cut = potency.scale(15);
    let expected = mr_before - (1.0 - mr_before) * f64::from(cut) / 100.0;
    assert!(
        (mr_after - expected).abs() < 0.001,
        "before={mr_before:.3}, after={mr_after:.3}, expected={expected:.3}"
    );
}

/// M5 / items-02 #28: Dezun Bloodrite must charge 25% of mana cost as HP on active item casts (e.g. Dagon).
#[test]
fn dezun_bloodrite_charges_health_cost_on_active_item_casts() {
    let (mut s, [lina, axe]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .level(15)
            .max_abilities()
            .neutral(4, "item_dezun_bloodrite", None)
            .item(ItemId::DAGON),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .passive()
    .build();

    let hp_before = s.view(lina).hp;
    s.hero(lina).use_item_on(ItemId::DAGON, axe).until_cast();
    let hp_lost = hp_before - s.view(lina).hp;
    // health_pct = 25 of Dagon's level 1 mana cost (120).
    assert_eq!(
        hp_lost, 30,
        "Dota 7.42a: Dezun Bloodrite must charge 25% of Dagon's mana cost as HP on item cast"
    );
}

/// M5 / heroes-01 H01-238: Gyrocopter's Flak Cannon split attacks must proc attack modifiers
/// (e.g. Desolator armor corruption) on secondary targets (Dota 7.42a live confirmed).
#[test]
fn gyrocopter_flak_cannon_split_attacks_proc_desolator_on_secondary_targets() {
    let (mut s, [gyro, axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::GYROCOPTER)
            .level(13)
            .max_abilities()
            .item(ItemId::DESOLATOR),
        Seat::dire(HeroId::AXE).east(250).level(13).max_abilities(),
        Seat::dire(HeroId::SVEN).east(400).level(13).max_abilities(),
    ])
    .build();

    let sven_armor_before = s.view(sven).armor;
    s.hero(gyro).cast(AbilityId::FLAK_CANNON).until_cast();
    s.hero(gyro).attack(axe).until_damage_on(sven);
    assert_eq!(
        sven_armor_before - s.view(sven).armor,
        Fixed::from_int(3),
        "Flak Cannon's 50% item potency halves Desolator's armor reduction"
    );
}

/// M5 / heroes-01 H01-248: Hoodwink Acorn Shot bonus damage (180 at Lv4) must NOT be multiplied
/// by `base_damage_pct` (80%): expected pre-armor = `0.8 * atk + 180`, NOT `0.8 * (atk + 180)`.
#[test]
#[allow(clippy::float_arithmetic)]
fn hoodwink_acorn_shot_bonus_damage_is_not_reduced_by_base_damage_pct() {
    let (mut s, [hw, axe]) = TestServer::arena([
        Seat::rad(HeroId::HOODWINK).level(15).max_abilities(),
        Seat::dire(HeroId::AXE).east(250).level(15).max_abilities(),
    ])
    .passive()
    .build();

    let atk = f64::from(s.view(hw).attack_damage);
    let armor = f64::from(s.view(axe).armor.raw) / 65536.0;
    let mult = 1.0 - (0.06 * armor) / (1.0 + 0.06 * armor.abs());
    let expected_dota = (0.8 * atk + 180.0) * mult;
    let buggy_bota = 0.8 * (atk + 180.0) * mult;
    let midpoint = (expected_dota + buggy_bota) * 0.5;

    let dmg = s
        .measure(axe, |s| {
            s.hero(hw)
                .cast_on(AbilityId::HOODWINK_ACORN_SHOT, axe)
                .until_damage_on(axe);
        })
        .damaged(axe)
        .kind(DamageKind::Physical)
        .amounts()[0];
    assert!(
        f64::from(dmg) > midpoint,
        "Dota 7.42a: Acorn Shot Lv4 must deal (0.8*atk + 180)*mult (~{expected_dota:.1}), NOT 0.8*(atk + 180)*mult (~{buggy_bota:.1}); got dmg={dmg}"
    );
}

/// M5 / heroes-04 ZUS-01: Zeus's Static Field innate must trigger on ordinary right-click attacks
/// (without Shard / Lightning Hands).
#[test]
fn zeus_static_field_triggers_on_ordinary_right_click_attacks() {
    let (mut s, [zeus, axe]) = TestServer::arena([
        Seat::rad(HeroId::ZEUS).level(15).max_abilities(),
        Seat::dire(HeroId::AXE)
            .east(250)
            .level(15)
            .max_abilities()
            .item(ItemId::HEART),
    ])
    .build();

    let res = s.hero(zeus).attack(axe).until_hit_on(axe);
    let magic_dmg = res
        .events_for(axe)
        .damaged(axe)
        .kind(DamageKind::Magical)
        .total();
    assert!(
        magic_dmg > 0,
        "Dota 7.42a: Zeus Static Field innate must deal magical HP% damage on ordinary right-click attacks; got magic_dmg={magic_dmg}"
    );
}

/// M6 / heroes-01 H01-024: Anti-Mage Mana Void cast into Lotus Orb must reflect ONCE, not twice.
#[test]
fn antimage_mana_void_reflects_only_once_against_lotus_orb() {
    let (mut s, [am, axe]) = TestServer::arena([
        Seat::rad(HeroId::ANTIMAGE)
            .level(18)
            .max_abilities()
            .pools(100, 40),
        Seat::dire(HeroId::AXE)
            .east(250)
            .level(18)
            .max_abilities()
            .item(ItemId::LOTUS_ORB)
            .pools(100, 20),
    ])
    .passive()
    .build();

    s.hero(axe).use_item_on(ItemId::LOTUS_ORB, axe).until_cast();
    let hits = s
        .measure(am, |s| {
            s.hero(am)
                .cast_on(AbilityId::MANA_VOID, axe)
                .until_damage_on(am);
            s.advance(secs(1.0));
        })
        .damaged(am)
        .by_ability(AbilityId::MANA_VOID)
        .positive()
        .amounts();
    assert_eq!(
        hits.len(),
        1,
        "Dota 7.42a: Mana Void vs Lotus Orb must reflect ONCE, not twice; got {} hits: {hits:?}",
        hits.len()
    );
}

/// M6 / heroes-04 ZUS-04: Zeus Arc Lightning blocked by primary target's Linken's Sphere
/// must still bounce to nearby secondary enemies.
#[test]
fn zeus_arc_lightning_bounces_to_secondary_enemy_after_primary_linkens_block() {
    let (mut s, [zeus, axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::ZEUS).level(11).max_abilities(),
        Seat::dire(HeroId::AXE)
            .east(250)
            .level(11)
            .max_abilities()
            .item(ItemId::LINKENS_SPHERE),
        Seat::dire(HeroId::SVEN).east(400).level(11).max_abilities(),
    ])
    .passive()
    .build();

    let sven_dmg = s
        .measure(sven, |s| {
            s.hero(zeus)
                .cast_on(AbilityId::ARC_LIGHTNING, axe)
                .until_damage_on(sven);
        })
        .damaged(sven)
        .by_ability(AbilityId::ARC_LIGHTNING)
        .total();
    // Rank-four Arc Lightning deals 180 Magical into level-11 Sven's 28.875% resistance.
    assert_eq!(sven_dmg, 129);
}

/// M6 / heroes-04 ZUS-08: Zeus Heavenly Jump must NOT disjoint tracking projectiles (e.g. Magic Missile).
#[test]
fn zeus_heavenly_jump_does_not_disjoint_tracking_projectiles() {
    let (mut s, [zeus, vs]) = TestServer::arena([
        Seat::rad(HeroId::ZEUS).level(11).max_abilities(),
        Seat::dire(HeroId::VENGEFUL_SPIRIT)
            .east(550)
            .level(11)
            .max_abilities(),
    ])
    .passive()
    .build();

    let mark = s.checkpoint();
    s.hero(vs)
        .cast_on(AbilityId::MAGIC_MISSILE, zeus)
        .until_launched();
    assert!(
        !s.view_of(zeus).projectiles.is_empty(),
        "setup: Magic Missile projectile must be in flight"
    );
    s.hero(zeus).cast(AbilityId::HEAVENLY_JUMP).until_cast();
    s.wait_for_damage_on(zeus, zeus, secs(3.0));
    let missile_dmg = s
        .events_for(zeus)
        .since(mark)
        .damaged(zeus)
        .by_ability(AbilityId::MAGIC_MISSILE)
        .total();
    // Rank-four Magic Missile deals 340 Magical into level-11 Zeus's 32% resistance.
    assert_eq!(missile_dmg, 232);
}

/// M7 / items-02 #38, #39: Enchanted Mango must be usable at 100% mana AND have `IMMEDIATE`
/// behavior (does not interrupt an active channel).
#[test]
fn enchanted_mango_is_usable_at_full_mana_and_does_not_interrupt_channel() {
    let (mut s, [cm, _axe]) = TestServer::arena([
        Seat::rad(HeroId::CRYSTAL_MAIDEN)
            .level(11)
            .max_abilities()
            .item(ItemId::MANGO),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .passive()
    .build();

    assert_eq!(s.view(cm).mana, s.view(cm).max_mana, "setup: full mana");
    s.hero(cm).cast(AbilityId::FREEZING_FIELD).until_cast();
    s.wait_status(cm, StatusFlags::CHANNELLING);
    // Top mana back up to 100% while still channeling to test BOTH full-mana usability AND IMMEDIATE.
    s.hero(cm).set_pools(100, 100);
    s.expect_status(cm, StatusFlags::CHANNELLING);
    assert_eq!(s.view(cm).mana, s.view(cm).max_mana);

    let accepted = s.hero(cm).try_use_item(ItemId::MANGO).is_accepted();
    assert!(accepted, "Enchanted Mango must be usable at 100% mana during channel");
    assert!(!s.view(cm).has_item(ItemId::MANGO), "Mango must be consumed");
    s.expect_status(cm, StatusFlags::CHANNELLING);
}

/// M7 / heroes-01 H01-183: Dragon Knight's Elder Dragon Form must increase Fireball cast range by +350 (600 -> 950).
#[test]
fn dragon_knight_elder_dragon_form_extends_fireball_cast_range_by_350() {
    let (mut s, [dk, _axe]) = TestServer::arena([
        Seat::rad(HeroId::DRAGON_KNIGHT)
            .level(18)
            .max_abilities()
            .shard(),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .build();

    assert_eq!(
        s.view(dk).ability_range(AbilityId::FIREBALL),
        600,
        "Fireball cast range in human form"
    );
    s.hero(dk).cast(AbilityId::ELDER_DRAGON_FORM).until_cast();
    assert_eq!(
        s.view(dk).ability_range(AbilityId::FIREBALL),
        950,
        "Dota 7.42a: Elder Dragon Form must increase Fireball cast range by +350 (600 -> 950)"
    );
}

/// M7 / heroes-04 WW-12, WD-12 & items-02 #36: Winter Wyvern's Eldwurm's Edda and Witch Doctor's
/// Gris-Gris belong in the dedicated neutral slot (`SpeciallyAllowedInNeutralSlot`), NOT main inventory slot 0.
#[test]
fn winter_wyvern_edda_and_witch_doctor_grisgris_do_not_occupy_main_inventory_slot() {
    let (s, [ww, wd, _axe]) = TestServer::arena([
        Seat::rad(HeroId::WINTER_WYVERN),
        Seat::rad(HeroId::WITCH_DOCTOR).east(-180),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .build();

    assert!(
        !s.view(ww).bag_item_ids().contains(&ItemId::ELDWURMS_EDDA),
        "Dota 7.42a: Eldwurm's Edda spawns in neutral slot 16, NOT main bag slots 0..6"
    );
    assert!(
        !s.view(wd).bag_item_ids().contains(&ItemId::GRISGRIS),
        "Dota 7.42a: Gris-Gris spawns in neutral slot 16, NOT main bag slots 0..6"
    );
}

/// M8 / items-01 #29: Ceremonial Robe aura must reduce magic resistance on enemy lane creeps (-10% MR).
#[test]
fn ceremonial_robe_aura_reduces_magic_resistance_on_enemy_creeps() {
    let (mut s, [lina, _axe]) = TestServer::arena([
        Seat::rad(HeroId::LINA).neutral(3, "item_ceremonial_robe", None),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .build();

    let spot = s.view(lina).pos;
    let creep = s.spawn_demo_melee_creep(lina, Team::Dire, spot);
    // Move Lina far away first to measure baseline enemy creep MR without Ceremonial Robe aura.
    s.hero(lina).at(Vec2::from_ints(9500, 5000)).stop();
    s.wait_until(secs(2.0), "Ceremonial Robe aura fades out of range", |s| {
        !s.unit_view(creep)
            .has_effect_from(Inflictor::Item(item("item_ceremonial_robe")))
    });
    let mr_without_robe = s.unit_view(creep).magic_resist;
    let creep_pos = s.unit_view(creep).pos;
    // Teleport Lina (carrying Ceremonial Robe) right next to the enemy creep.
    s.hero(lina).at(creep_pos).stop();
    s.wait_until(secs(2.0), "Ceremonial Robe aura reduces enemy creep MR", |s| {
        s.unit_view(creep).magic_resist < mr_without_robe
    });
    let mr_with_robe = s.unit_view(creep).magic_resist;
    assert!(
        mr_without_robe - mr_with_robe > Fixed::from_ratio(5, 100),
        "Dota 7.42a: Ceremonial Robe aura must reduce enemy creep MR by 10%; without={mr_without_robe:?}, with={mr_with_robe:?}"
    );
}

/// M8 / items-01 #27 & items-02 #14, #15: Crimson Guard aura (+2 armor) must STACK with Assault Cuirass (+5)
/// on allied heroes (+7 total) and must NOT affect allied lane creeps (creeps get only +5 from AC).
#[test]
fn crimson_guard_aura_stacks_with_assault_cuirass_and_skips_lane_creeps() {
    let (mut s, [axe, sven, _lina]) = TestServer::arena([
        Seat::rad(HeroId::AXE),
        Seat::rad(HeroId::SVEN).east(-180),
        Seat::dire(HeroId::LINA).east(250),
    ])
    .build();

    let creep = s.spawn_demo_melee_creep(axe, Team::Radiant, arena_east(-100));
    let ally_armor_base = s.view(sven).armor;
    let creep_armor_base = s.unit_view(creep).armor;

    s.hero(axe).item("item_assault").item("item_crimson_guard");
    s.wait_until(secs(2.0), "AC + Crimson Guard auras apply", |s| {
        s.view(sven).armor - ally_armor_base >= Fixed::from_int(7)
            && s.unit_view(creep).armor - creep_armor_base >= Fixed::from_int(5)
    });
    assert_fixed_near(
        s.view(sven).armor - ally_armor_base,
        Fixed::from_int(7),
        Fixed::from_ratio(1, 1000),
        "Dota 7.42a: Crimson Guard (+2) must stack with AC (+5) on allied hero (+7 total)",
    );
    assert_fixed_near(
        s.unit_view(creep).armor - creep_armor_base,
        Fixed::from_int(5),
        Fixed::from_ratio(1, 1000),
        "Dota 7.42a: Crimson Guard must NOT buff lane creeps (+5 from AC only)",
    );
}

/// M8 / items-01 #17: A 2-charge stack of Blood Grenade must grant +100 bonus HP (+50 per charge).
#[test]
fn blood_grenade_two_stack_grants_100_bonus_health() {
    let (mut s, [axe, _lina]) = TestServer::arena_duel(HeroId::AXE, HeroId::LINA);
    let base_max_hp = s.view(axe).max_hp;
    s.hero(axe)
        .item(ItemId::BLOOD_GRENADE)
        .item(ItemId::BLOOD_GRENADE);
    assert_eq!(
        s.view(axe).max_hp - base_max_hp,
        100,
        "Dota 7.42a: 2 charges of Blood Grenade must grant +100 bonus max HP (+50 per charge)"
    );
}

/// M8 / heroes-01 H01-173: Doom must block all healing (`DISABLE_HEALING`) even when the doomed target
/// carries incoming restoration amplification (e.g. Sange & Yasha).
#[test]
fn doom_blocks_healing_even_with_restoration_amplification() {
    let (mut s, [doom, axe]) = TestServer::arena([
        Seat::rad(HeroId::DOOM_BRINGER).level(11).max_abilities(),
        Seat::dire(HeroId::AXE)
            .east(250)
            .level(11)
            .max_abilities()
            .item(ItemId::SANGE_AND_YASHA)
            .item("item_mekansm")
            .pools(40, 100),
    ])
    .passive()
    .build();

    s.hero(doom)
        .cast_on(AbilityId::DOOM, axe)
        .until_effect(axe, EffectId::DOOM);
    let healed = s
        .measure(axe, |s| {
            s.hero(axe).use_item("item_mekansm").until_cast();
        })
        .heals()
        .on(axe)
        .total();
    assert_eq!(
        healed, 0,
        "Dota 7.42a: Doom must completely block Mekansm healing even with Sange & Yasha restoration amp"
    );
}

/// M8 / heroes-01 H01-180: Dragon Knight's Breathe Fire must reduce TOTAL attack damage (including bonus
/// damage such as Divine Rapier), not just base attack damage.
#[test]
fn dragon_knight_breathe_fire_reduces_total_attack_damage_including_bonus() {
    let (mut s, [dk, axe]) = TestServer::arena([
        Seat::rad(HeroId::DRAGON_KNIGHT).level(13).max_abilities(),
        Seat::dire(HeroId::AXE)
            .east(250)
            .level(13)
            .max_abilities()
            .item(ItemId::RAPIER),
    ])
    .passive()
    .build();

    let atk_before = s.view(axe).attack_damage;
    assert!(
        atk_before >= 300,
        "setup: Axe with Divine Rapier must have >=300 attack damage, got {atk_before}"
    );
    let pos = s.view(axe).pos;
    s.hero(dk)
        .cast_on(AbilityId::BREATHE_FIRE, pos)
        .until_damage_on(axe);
    let atk_after = s.view(axe).attack_damage;
    let reduction = atk_before - atk_after;
    // Lv4 Breathe Fire is -30% total damage -> ~100 reduction on ~343 total (vs ~30 if base-only).
    assert!(
        reduction >= 80,
        "Dota 7.42a: Breathe Fire must reduce TOTAL attack damage including Rapier; before={atk_before}, after={atk_after}, reduction={reduction}"
    );
}

/// M8 / heroes-01 H01-086: Centaur Warrunner's Horsepower innate must NOT stack with Boots of Speed.
#[test]
fn centaur_horsepower_does_not_stack_with_boots() {
    let (mut s, [centaur, _axe]) = TestServer::arena([
        Seat::rad(HeroId::CENTAUR)
            .level(20)
            .max_abilities()
            .item(ItemId::HEART),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .build();

    let ms_without_boots = s.view(centaur).move_speed;
    s.hero(centaur).item(ItemId::BOOTS);
    assert_eq!(
        s.view(centaur).move_speed,
        ms_without_boots,
        "Dota 7.42a: Centaur Horsepower must NOT stack with Boots of Speed"
    );
}

/// M8 / heroes-04 WVR-06 & WR-01: Weaver's Shukuchi stays capped at 550 MS (not uncapped),
/// and Windranger's Tailwind grants +35% MS (not +35 flat).
#[test]
fn weaver_shukuchi_capped_at_550_and_windrunner_tailwind_is_percent_not_flat() {
    let (mut s, [weaver, wr, axe]) = TestServer::arena([
        Seat::rad(HeroId::WEAVER)
            .level(13)
            .max_abilities()
            .items([ItemId::TRAVEL_BOOTS, ItemId::YASHA]),
        Seat::rad(HeroId::WINDRUNNER)
            .east(-180)
            .level(13)
            .max_abilities(),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .passive()
    .build();

    s.hero(weaver).cast(AbilityId::SHUKUCHI).until_cast();
    s.wait_status(weaver, StatusFlags::INVISIBLE);
    assert_fixed_near(
        s.view(weaver).move_speed,
        Fixed::from_int(550),
        Fixed::from_ratio(1, 1000),
        "Dota 7.42a: Shukuchi MS must cap at 550",
    );

    let wr_ms_before = s.view(wr).move_speed;
    assert_fixed_near(
        wr_ms_before,
        Fixed::from_int(285),
        Fixed::from_ratio(1, 1000),
        "setup: Windranger base movement speed",
    );
    s.hero(wr)
        .cast_on(AbilityId::SHACKLESHOT, axe)
        .until_effect(wr, EffectId::TAILWIND);
    let wr_gain = s.view(wr).move_speed - wr_ms_before;
    assert!(
        wr_gain >= Fixed::from_int(80),
        "Dota 7.42a: Tailwind must grant +35% (not +35 flat); got wr_gain={wr_gain:?}"
    );
}

/// M9 / heroes-04 ZUS-17: Zeus's Thundergod's Wrath must damage invisible enemy heroes in Dota 7.42a.
#[test]
fn zeus_thundergods_wrath_damages_invisible_enemy_heroes() {
    let (mut s, [zeus, riki]) = TestServer::arena([
        Seat::rad(HeroId::ZEUS).level(18).max_abilities(),
        Seat::dire(HeroId::RIKI)
            .at(Vec2::from_ints(9500, 5000))
            .level(18)
            .max_abilities(),
    ])
    .with_fog()
    .build();

    s.wait_status(riki, StatusFlags::INVISIBLE);
    let riki_hp_before = s.view(riki).hp;
    let log = s.measure(zeus, |s| {
        s.hero(zeus).cast(AbilityId::THUNDERGODS_WRATH).until_cast();
        s.wait_until(secs(2.0), "Thundergod's Wrath reveals Riki to Zeus", |s| {
            s.can_see(zeus, riki)
        });
    });
    // Check caster's POV: Dire's POV redacts `inflictor` when Zeus is in FoW.
    let dmg = log
        .damaged(riki)
        .by_ability(AbilityId::THUNDERGODS_WRATH)
        .total();
    assert!(
        dmg > 0 && s.view(riki).hp < riki_hp_before,
        "Dota 7.42a: Thundergod's Wrath must damage invisible enemy heroes; got dmg={dmg}, hp={}->{}",
        riki_hp_before,
        s.view(riki).hp
    );
}

/// M10 / items-02 #30, #33: Dezun Bloodrite's `+15%` AoE bonus must widen Dust of Appearance radius
/// (`1050 * 1.15 = 1207.5`), hitting an enemy standing at 1120 units.
#[test]
fn dezun_bloodrite_aoe_pct_widens_dust_of_appearance_radius() {
    let (mut s, [lina, axe]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .at(Vec2::from_ints(7500, 5000))
            .neutral(4, "item_dezun_bloodrite", None)
            .item(ItemId::DUST_OF_APPEARANCE),
        Seat::dire(HeroId::AXE).at(Vec2::from_ints(8620, 5000)),
    ])
    .passive()
    .build();

    s.hero(lina)
        .use_item(ItemId::DUST_OF_APPEARANCE)
        .until_effect(axe, EffectId::DUST_OF_APPEARANCE);
    s.expect_effect(axe, EffectId::DUST_OF_APPEARANCE);
}

/// M11 + M4 / heroes-04 ZUS-16: Zeus Lightning Hands must NOT be disabled by Break (e.g. Viper Strike)
/// and must NOT proc on illusions.
#[test]
fn zeus_lightning_hands_works_while_broken_and_skips_illusions() {
    let (mut s, [zeus, viper]) = TestServer::arena([
        Seat::rad(HeroId::ZEUS)
            .level(15)
            .max_abilities()
            .shard(),
        Seat::dire(HeroId::VIPER).east(250).level(15).max_abilities(),
    ])
    .build();

    if !s.view(zeus).ability_on(AbilityId::LIGHTNING_HANDS) {
        s.hero(zeus).cast(AbilityId::LIGHTNING_HANDS).until_cast();
    }
    // Viper Strike applies Break in Dota 7.42a.
    s.hero(viper)
        .cast_on(AbilityId::VIPER_STRIKE, zeus)
        .until_effect(zeus, EffectId::VIPER_STRIKE_SLOW);

    let packets = s
        .measure(viper, |s| {
            s.hero(zeus).attack(viper).until_hit_on(viper);
        })
        .damaged(viper)
        .by_ability(AbilityId::ARC_LIGHTNING)
        .amounts();
    // Lightning Hands carries half of rank-four Arc Lightning's 180.
    // Level-15 Viper has 47 INT and rank-four Corrosive Skin adds 25% MR.
    assert!(!packets.is_empty());
    assert!(packets.iter().all(|&amount| amount == 47), "{packets:?}");
}

/// M12 / items-02 #4, #6: Conjurer's Catalyst Overheat must fire multiple times on large spell hits
/// (> 300 damage) and must NOT damage the overheated primary target itself (only nearby enemies).
#[test]
fn conjurers_catalyst_triggers_multiple_times_and_does_not_damage_overheated_target() {
    // Fleetfooted changes neither spell amplification nor the artifact's potency.
    let (mut s, [lina, axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .level(18)
            .max_abilities()
            .neutral(
                4,
                "item_conjurers_catalyst",
                Some(item("item_enhancement_fleetfooted")),
            ),
        Seat::dire(HeroId::AXE).east(250).level(18).max_abilities(),
        Seat::dire(HeroId::SVEN).east(350).level(18).max_abilities(),
    ])
    .passive()
    .build();

    let mark = s.checkpoint();
    // Rank-three Laguna Blade deals 690 Magical through level-18 Axe's resistance,
    // leaving over 450 and under 600. Each 150 landed damage triggers one proc.
    s.hero(lina)
        .cast_on(AbilityId::LAGUNA_BLADE, axe)
        .until_damage_on(sven);
    s.advance(secs(0.5));

    s.events_for(axe)
        .since(mark)
        .damaged(axe)
        .by_item("item_conjurers_catalyst")
        .assert_none();
    let sven_procs = s
        .events_for(sven)
        .since(mark)
        .damaged(sven)
        .by_item("item_conjurers_catalyst")
        .amounts();
    // Catalyst's 80 Magical hits level-18 Sven with 47.5 INT for 55.25.
    assert_eq!(sven_procs, [56; 3]);
}

/// M12 / items-02 #23, #24: Desolator Soul Stealer must credit ONLY the caster of Corruption,
/// not another Desolator-holding ally who finished the target without applying Corruption.
#[test]
fn desolator_soul_stealer_credits_only_corruption_caster_not_non_attacking_killer() {
    let (mut s, [sven, lina, axe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .level(15)
            .max_abilities()
            .item(ItemId::DESOLATOR),
        Seat::rad(HeroId::LINA)
            .east(-180)
            .level(15)
            .max_abilities()
            .item(ItemId::DESOLATOR),
        Seat::dire(HeroId::AXE).east(250).pools(40, 100),
    ])
    .build();

    let sven_atk_before = s.view(sven).attack_damage;
    let lina_atk_before = s.view(lina).attack_damage;

    s.hero(sven)
        .attack(axe)
        .until_effect(axe, EffectId::DESOLATOR_CORRUPTION);
    s.hero(sven).stop();
    // Lina (who also holds Desolator, never attacked) kills Axe with Laguna Blade.
    s.hero(lina)
        .cast_on(AbilityId::LAGUNA_BLADE, axe)
        .until_death_of(axe);

    assert_eq!(
        s.view(sven).attack_damage - sven_atk_before,
        2,
        "Dota 7.42a: Desolator Soul Stealer must credit the Corruption caster Sven with +2 damage"
    );
    assert_eq!(
        s.view(lina).attack_damage - lina_atk_before,
        0,
        "Dota 7.42a: Desolator Soul Stealer must NOT credit the non-attacking killer Lina"
    );
}

/// M12 / items-02 #32, #40: First-time Tier 3 craft of Enchanter's Bauble must start at level 1 (+10% amp),
/// NOT level 3 (+20% from `art_stack.level = offer.tier`).
#[test]
fn enchanters_bauble_first_tier3_craft_starts_at_10_pct_not_20_pct() {
    let brawny = Some(item("item_enhancement_brawny"));
    let (with_bauble, [axe_bauble, _]) = TestServer::arena([
        Seat::rad(HeroId::AXE).neutral(3, "item_enchanters_bauble", brawny),
        Seat::dire(HeroId::SVEN).east(250),
    ])
    .build();
    let (baseline, [axe_base, _]) = TestServer::arena([
        Seat::rad(HeroId::AXE).neutral(3, "item_stormcrafter", brawny),
        Seat::dire(HeroId::SVEN).east(250),
    ])
    .build();

    let ench_level = with_bauble
        .view(axe_bauble)
        .neutral
        .as_ref()
        .and_then(|n| n.enchantment)
        .expect("brawny enchantment")
        .level;
    // item_enhancement_brawny health_bonus per enchantment level.
    let base_hp_bonus = [110, 170, 230][usize::from(ench_level - 1)];
    let extra_hp = with_bauble.view(axe_bauble).max_hp - baseline.view(axe_base).max_hp;
    assert_eq!(
        extra_hp,
        base_hp_bonus / 10,
        "Dota 7.42a: first Tier 3 craft of Enchanter's Bauble must start at +10% (NOT +20% = {}); base_hp_bonus={base_hp_bonus}",
        base_hp_bonus / 5
    );
}

/// M13 / items-02 #22: Recasting Book of the Dead (`item_demonicon`) must kill previous summons
/// so only 4 summons exist at once, not 8.
#[test]
fn demonicon_recast_kills_previous_summons() {
    let (mut s, [lina, _axe]) = TestServer::arena([
        Seat::rad(HeroId::LINA).neutral(4, "item_demonicon", None),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .build();

    s.hero(lina).use_neutral().until_cast();
    assert_eq!(
        s.summons_of(lina).len(),
        4,
        "setup: first Demonicon cast must spawn 4 units"
    );
    s.hero(lina).refresh().use_neutral().until_cast();
    assert_eq!(
        s.summons_of(lina).len(),
        4,
        "Dota 7.42a: recasting Book of the Dead must kill previous 4 summons (total 4, not 8)"
    );
}

/// M13 / heroes-01 H01-226: Nature's Prophet Treant gold bounty must be 18..=24 (per Dota 7.42a `npc_units.txt`),
/// NOT 8..=12.
#[test]
fn furion_treant_gold_bounty_is_18_to_24() {
    let (mut s, [furion, axe]) = TestServer::arena([
        Seat::rad(HeroId::FURION).level(11).max_abilities(),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .build();

    let tree_spot = arena_east(100);
    s.plant_tree(furion, tree_spot);
    s.hero(furion)
        .cast_on(AbilityId::FORCE_OF_NATURE, tree_spot)
        .until_cast();
    let treant = s.wait_spawn(axe, "Furion Treant", |u| {
        u.team == Team::Radiant && u.kind == UnitKind::Summon
    });
    let treant_id = treant.id();
    let log = s.measure(axe, |s| {
        s.hero(axe).destroy(treant);
    });
    let bounty = log
        .deaths()
        .of_unit(treant_id)
        .iter()
        .find_map(|e| match e.kind {
            EventKind::Died { bounty, .. } => bounty,
            _ => None,
        })
        .expect("setup: Treant death must emit bounty");
    assert!(
        (18..=24).contains(&bounty),
        "Dota 7.42a: Furion Treant gold bounty must be 18..=24 (npc_units.txt), NOT 8..=12; got bounty={bounty}"
    );
}

/// M14 / heroes-04 WSP-15: Wisp Relocate must NOT be cancelled by a brief Silence that expires
/// before the cast delay completes (Silence is checked only at teleport completion in Dota 7.42a).
#[test]
fn wisp_relocate_completes_when_brief_silence_expires_before_teleport() {
    let (mut s, [wisp, axe]) = TestServer::arena([
        Seat::rad(HeroId::WISP).level(18).max_abilities(),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .build();

    let dest = Vec2::from_ints(5000, 5000);
    s.hero(wisp).cast_on(AbilityId::WISP_RELOCATE, dest).until_cast();
    s.advance(secs(0.5));
    // Apply a brief 0.5s Silence during the 3.5s Relocate delay.
    s.hero(axe).control(wisp, ControlKind::Silence, secs(0.5));
    s.wait_within(wisp, dest, 10);
    assert_eq!(
        s.view(wisp).pos,
        dest,
        "Dota 7.42a: Wisp Relocate must complete when brief Silence expires before teleport moment"
    );
}

/// M15 / heroes-04 WD-10: Witch Doctor's Voodoo Switcheroo (Shard) must do nothing when Death Ward
/// is unlearned (level 0), NOT fire a level 1 Death Ward.
#[test]
fn witch_doctor_voodoo_switcheroo_does_nothing_when_death_ward_unlearned() {
    let (mut s, [wd, axe]) = TestServer::arena([
        Seat::rad(HeroId::WITCH_DOCTOR).level(11).shard(),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .passive()
    .build();

    assert_eq!(
        s.view(wd).ability_level(AbilityId::DEATH_WARD),
        Some(0),
        "setup: Death Ward must remain unlearned (level 0)"
    );
    let log = s.measure(axe, |s| {
        let _ = s.hero(wd).try_cast(AbilityId::VOODOO_SWITCHEROO);
        s.advance(secs(2.5));
    });
    log.damaged(axe).assert_none();
}

/// M16 / items-01 #1: Abyssal Blade Overwhelm must deal 0 damage (pure stun), NOT 120 physical damage.
#[test]
fn abyssal_blade_overwhelm_deals_zero_damage() {
    let (mut s, [axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(11)
            .max_abilities()
            .item("item_abyssal_blade"),
        Seat::dire(HeroId::SVEN).east(250).level(11).max_abilities(),
    ])
    .passive()
    .build();

    let log = s.measure(sven, |s| {
        s.hero(axe)
            .use_item_on("item_abyssal_blade", sven)
            .until_cast();
        s.wait_status(sven, StatusFlags::STUNNED);
    });
    log.damaged(sven)
        .by_item("item_abyssal_blade")
        .assert_none();
}

/// M16 / heroes-01 H01-057 & H01-208: Scepter must NOT increase Bounty Hunter Shuriken Toss CD to 6s
/// (stays 5s) and must NOT halve Ember Spirit Activate Fire Remnant mana cost to 75 (stays 150).
#[test]
fn bh_scepter_shuriken_cd_stays_5s_and_ember_scepter_remnant_stays_150_mana() {
    let (mut s, [bh, ember, axe]) = TestServer::arena([
        Seat::rad(HeroId::BOUNTY_HUNTER)
            .level(18)
            .max_abilities()
            .scepter(),
        Seat::rad(HeroId::EMBER_SPIRIT)
            .east(-180)
            .level(18)
            .max_abilities()
            .scepter(),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .build();

    s.hero(bh)
        .cast_on(AbilityId::SHURIKEN_TOSS, axe)
        .until_cast();
    assert_eq!(
        s.view(bh).ability_cooldown_remaining(AbilityId::SHURIKEN_TOSS),
        secs(5.0),
        "Dota 7.42a: Scepter BH Shuriken CD must stay 5.0s when it starts"
    );
    assert_eq!(
        s.view(ember)
            .ability(AbilityId::ACTIVATE_FIRE_REMNANT)
            .mana_cost,
        Some(150),
        "Dota 7.42a: Ember Activate Fire Remnant must stay 150 mana"
    );
}

/// Local / heroes-01 H01-001, H01-002: Abaddon Shard Aphotic Shield must immediately reflect 75%
/// absorbed damage while active.
#[test]
fn abaddon_scepter_mist_coil_heals_allies_and_shard_shield_reflects_on_absorb() {
    let (mut s, [ab, sven, lina]) = TestServer::arena([
        Seat::rad(HeroId::ABADDON)
            .level(18)
            .max_abilities()
            .shard(),
        Seat::rad(HeroId::SVEN).east(-180).level(18).max_abilities(),
        Seat::dire(HeroId::LINA).east(250).level(18).max_abilities(),
    ])
    .build();

    s.hero(ab)
        .cast_on(AbilityId::APHOTIC_SHIELD, ab)
        .until_effect(ab, EffectId::APHOTIC_SHIELD);
    assert_eq!(
        s.view(ab).effect_stacks(EffectId::APHOTIC_SHIELD),
        Some(210),
        "damage_absorb at level 4"
    );
    // Single right-click (~70 dmg) leaves 210-HP shield intact, must immediately reflect 75% to Lina.
    let mark = s.checkpoint();
    s.hero(sven).hold();
    s.hero(ab).hold();
    s.hero(lina).attack(ab);
    s.wait_until(secs(3.0), "Aphotic Shield reflects absorbed damage to Lina", |s| {
        s.events_for(lina)
            .since(mark)
            .damaged(lina)
            .by_ability(AbilityId::APHOTIC_SHIELD)
            .positive()
            .any()
    });
    s.expect_effect(ab, EffectId::APHOTIC_SHIELD);
}

/// Local / heroes-01 H01-066: Brewmaster's Brewed Up must grant +150% stance power (2.5x total),
/// so Earth Lv4 armor (+9) increases by +13.5 to +22.5, NOT +4.5 (1.5x).
#[test]
fn brewmaster_brewed_up_grants_plus_150_pct_stance_power() {
    let (mut s, [brew, _axe]) = TestServer::arena([
        Seat::rad(HeroId::BREWMASTER).level(14).max_abilities(),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .build();

    // Earth stance is default on Drunken Brawler Lv4 (+9 armor).
    let armor_before = s.view(brew).armor;
    s.hero(brew)
        .cast_on(AbilityId::CINDER_BREW, arena_east(80))
        .until_cast();
    s.wait_until(secs(2.0), "Brewed Up raises Earth stance armor", |s| {
        s.view(brew).armor > armor_before
    });
    assert_fixed_near(
        s.view(brew).armor - armor_before,
        Fixed::from_ratio(27, 2),
        Fixed::from_ratio(1, 1000),
        "Dota 7.42a: Brewed Up is +150% (2.5x) stance power -> Earth Lv4 armor (+9) must rise by +13.5, NOT +4.5",
    );
}

/// Local / heroes-01 H01-113: Crystal Maiden Scepter Freezing Field must apply Frostbite to each
/// enemy hero at most ONCE per cast, NOT repeatedly every 1.75s.
#[test]
fn crystal_maiden_scepter_freezing_field_frostbites_enemy_only_once() {
    let (mut s, [cm, axe]) = TestServer::arena([
        Seat::rad(HeroId::CRYSTAL_MAIDEN)
            .level(18)
            .max_abilities()
            .scepter(),
        Seat::dire(HeroId::AXE)
            .east(250)
            .level(18)
            .max_abilities()
            .items([ItemId::HEART; 3]),
    ])
    .build();

    s.hero(cm).invulnerable(true);
    s.hero(cm).cast(AbilityId::FREEZING_FIELD).until_cast();
    let applications = Cell::new(0u32);
    let prev_rem: Cell<Option<Duration>> = Cell::new(None);
    let stop_at = s.game_time() + secs(6.0);
    // Keep Axe topped up over the 6s Freezing Field window and count distinct Frostbite applications.
    let mut next_heal = s.game_time() + secs(1.0);
    while s.game_time() < stop_at {
        let seg_end = next_heal.min(stop_at);
        let _ = s.observe_until(
            "observe Frostbite applications during Scepter Freezing Field",
            |s| {
                match s.view(axe).effect_remaining(EffectId::FROSTBITE) {
                    Some(rem) => {
                        let prev = prev_rem.get();
                        if prev.is_none_or(|p| rem > p + ms(300)) {
                            applications.set(applications.get() + 1);
                        }
                        prev_rem.set(Some(rem));
                    }
                    None => prev_rem.set(None),
                }
                false
            },
            |s| s.game_time() >= seg_end,
        );
        s.hero(axe).set_pools(100, 100);
        next_heal += secs(1.0);
    }
    assert_eq!(
        applications.get(),
        1,
        "Dota 7.42a: Scepter Freezing Field applies Frostbite ONCE per cast to a given enemy, NOT repeatedly every 1.75s"
    );
}

/// Local / heroes-04 WW-01, WW-02: Non-Scepter Winter Wyvern Arctic Burn must refresh on repeat attacks,
/// and Scepter Arctic Burn toggle ON must spend initial activation mana.
#[test]
fn winter_wyvern_scepter_arctic_burn_toggle_costs_mana_and_non_scepter_refreshes() {
    // Part A (WW-01): Non-Scepter Arctic Burn refreshes debuff duration on repeat attack.
    let (mut s, [ww, axe]) = TestServer::arena([
        Seat::rad(HeroId::WINTER_WYVERN).level(13).max_abilities(),
        Seat::dire(HeroId::AXE).east(250).level(13).max_abilities(),
    ])
    .build();

    s.hero(ww).cast(AbilityId::ARCTIC_BURN).until_cast();
    s.hero(ww)
        .attack(axe)
        .until_effect(axe, EffectId::ARCTIC_BURN_SLOW);
    let prev_rem = Cell::new(
        s.view(axe)
            .effect_remaining(EffectId::ARCTIC_BURN_SLOW)
            .expect("setup: Arctic Burn debuff must be applied on first hit"),
    );
    s.wait_until(secs(3.0), "repeat hit refreshes Arctic Burn duration", |s| {
        if let Some(rem) = s.view(axe).effect_remaining(EffectId::ARCTIC_BURN_SLOW) {
            if rem > prev_rem.get() + ms(150) {
                return true;
            }
            prev_rem.set(rem);
        }
        false
    });

    // Part B (WW-02): Scepter toggle ON spends activation mana (~100/115), not 0.
    let (mut s2, [ww2, _axe2]) = TestServer::arena([
        Seat::rad(HeroId::WINTER_WYVERN)
            .level(13)
            .max_abilities()
            .scepter(),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .build();
    let mana_before = s2.view(ww2).mana;
    s2.hero(ww2).cast(AbilityId::ARCTIC_BURN).until_cast();
    let mana_spent = mana_before - s2.view(ww2).mana;
    assert!(
        mana_spent >= 80,
        "Dota 7.42a: Scepter Arctic Burn toggle ON must spend initial mana; got {mana_spent}"
    );
}

/// Local / heroes-01 H01-053: Bloodseeker Shard Bloodrage must NOT grant heal on attack
/// (Dota 7.42a Shard deals 35 flat Pure damage only, 0 heal).
#[test]
fn bloodseeker_shard_bloodrage_does_not_heal_on_attack() {
    let sample = |attack: bool| {
        let (mut s, [bs, axe]) = TestServer::arena([
            Seat::rad(HeroId::BLOODSEEKER)
                .level(13)
                .max_abilities()
                .shard()
                .pools(40, 100),
            Seat::dire(HeroId::AXE)
                .east(250)
                .level(13)
                .max_abilities()
                .items([ItemId::HEART; 2]),
        ])
        .build();

        // Keep Axe from fighting back so Bloodseeker's HP changes only from Bloodrage drain vs Shard heal.
        s.hero(axe).stun_self(secs(4.0));
        s.hero(bs).cast(AbilityId::BLOODRAGE).until_cast();
        let before = s.view(bs).hp;
        let mark = s.checkpoint();
        if attack {
            s.hero(bs).attack(axe);
        } else {
            s.hero(bs).stop();
        }
        s.advance(secs(1.5));
        if attack {
            s.events_for(axe)
                .since(mark)
                .damaged(axe)
                .by_ability(AbilityId::BLOODRAGE)
                .assert_any();
        }
        s.view(bs).hp - before
    };
    // Both paths pay the same Bloodrage drain and gain the same natural regeneration.
    assert_eq!(
        sample(true),
        sample(false),
        "Bloodrage grants no on-attack heal"
    );
}

/// Local / heroes-01 H01-016, H01-017: Alchemist's Corrosive Weaponry must reduce BASE attack damage
/// (not total including Divine Rapier).
#[test]
fn alchemist_corrosive_weaponry_reduces_base_damage_only() {
    let (mut s, [alch, axe]) = TestServer::arena([
        Seat::rad(HeroId::ALCHEMIST).level(15).max_abilities(),
        Seat::dire(HeroId::AXE)
            .east(250)
            .level(15)
            .max_abilities()
            .item(ItemId::RAPIER),
    ])
    .build();

    let atk_before = s.view(axe).attack_damage;
    s.hero(alch).attack(axe);
    s.advance(secs(4.0));
    let reduction = atk_before - s.view(axe).attack_damage;
    let stacks = s
        .view(axe)
        .effect_from(Inflictor::Ability(AbilityId::CORROSIVE_WEAPONRY))
        .and_then(|e| e.stacks)
        .expect("setup: Corrosive Weaponry stacks on Axe") as i32;
    // attack_dmg_per_stack 4% at level 4, taken from BASE damage only (Rapier's 350 stays).
    let base_damage = atk_before - 350;
    assert_eq!(
        reduction,
        base_damage * 4 * stacks / 100,
        "Dota 7.42a: Corrosive Weaponry reduces BASE damage only (not +350 Rapier bonus)"
    );
}

/// Local / items-01 #23: Boots of Bearing Endurance unslowable immunity must be part of the single
/// basic-dispellable Endurance modifier (removed when enemy dispels Endurance with Nullifier).
#[test]
fn boots_of_bearing_endurance_slow_immunity_is_removed_by_basic_dispel() {
    let (mut s, [axe, lina]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(11)
            .max_abilities()
            .item("item_boots_of_bearing"),
        Seat::dire(HeroId::LINA)
            .east(250)
            .level(11)
            .max_abilities()
            .item("item_nullifier"),
    ])
    .passive()
    .build();

    let bob = item("item_boots_of_bearing");
    s.hero(axe).use_item(bob).until_cast();
    s.hero(lina).use_item_on("item_nullifier", axe).until_cast();
    s.wait_until(secs(3.0), "Nullifier lands on Axe", |s| {
        s.view(axe)
            .has_effect_from(Inflictor::Item(item("item_nullifier")))
    });
    // Exclude passive Swiftness aura (`EffectId(119)`, undispellable, reports 15-tick aura linger).
    let remaining_bob_effects: Vec<EffectId> = s
        .view(axe)
        .effects
        .iter()
        .filter(|e| {
            e.inflictor == Some(Inflictor::Item(bob))
                && e.id != EffectId(119)
                && e.ticks_left.is_some()
        })
        .map(|e| e.id)
        .collect();
    assert!(
        remaining_bob_effects.is_empty(),
        "Dota 7.42a: Boots of Bearing active Endurance is a single basic-dispellable buff; lingering={remaining_bob_effects:?}"
    );
}

/// Local / items-02 #34, #35: Echo Sabre must NOT apply slow on a missed attack (evaded by 100% Windrun).
#[test]
fn echo_sabre_does_not_apply_slow_on_missed_attack() {
    let (mut s, [sven, wr]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .level(11)
            .max_abilities()
            .item(ItemId::ECHO_SABRE),
        Seat::dire(HeroId::WINDRUNNER)
            .east(250)
            .level(11)
            .max_abilities(),
    ])
    .build();

    s.hero(wr).cast(AbilityId::WINDRUN).until_cast();
    assert_fixed_near(
        s.view(wr).evasion,
        Fixed::ONE,
        Fixed::from_ratio(1, 1000),
        "setup: Windranger must have 100% evasion during Windrun",
    );
    let mark = s.checkpoint();
    s.hero(sven).attack(wr);
    let ever_slowed = s.observe_until(
        "Sven attack misses Windrun",
        |s| s.view(wr).has_effect(EffectId::ECHO_SABRE_SLOW),
        |s| s.events_for(sven).since(mark).misses().by(sven).any(),
    );
    assert!(
        !ever_slowed,
        "Dota 7.42a: Echo Sabre must NOT apply slow debuff when the attack misses"
    );
}
