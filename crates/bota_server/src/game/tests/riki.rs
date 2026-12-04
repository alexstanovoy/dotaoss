//! Riki (`npc_dota_hero_riki`) Dota 7.42 end-to-end tests.

use bota_core::{ModifierKind, Odds, Talent, facing_towards, rules};
use bota_proto::{
    Angle, EffectId, EventKind, Fixed, HeroId, ItemId, Order, RejectReason, SlotId, Target, Team,
    Vec2,
};

use crate::game::{Dispel, DispelPower, Event, Modifier, wire_id};

use super::hero_harness::{
    HeroTestFixture, give_item, grant_scepter, grant_shard, grant_talent, push_attack_hit, stats_of,
};

const SMOKE: u8 = 0;
const BLINK: u8 = 1;
const TRICKS: u8 = 2;

fn riki_fixture(enemy_offset: i32) -> HeroTestFixture {
    HeroTestFixture::new(HeroId::RIKI, enemy_offset)
}

#[test]
fn riki_base_stats_and_innate_backstab_angle_scaling_deny_potency_illusion_and_break() {
    // A ranged foe, so that no block of its own takes anything off the strikes compared.
    let mut fx = HeroTestFixture::with_foe(HeroId::RIKI, HeroId::SHADOW_FIEND, 120);

    // Face enemy AWAY from Riki (East = 0, Riki is West of enemy) -> Backstab triggers!
    fx.world.transform.get_mut(fx.foe).unwrap().facing = Angle { brads: 0 };
    fx.world.refresh_stats();
    let hp_before = fx.hp(fx.foe);
    push_attack_hit(&mut fx.world, fx.hero, fx.foe, 10);
    fx.step(1);
    let dmg_behind = hp_before - fx.hp(fx.foe);

    // Face enemy TOWARDS Riki (West = 32768) -> NO Backstab!
    fx.world.transform.get_mut(fx.foe).unwrap().facing = Angle { brads: 32_768 };
    let hp_before2 = fx.hp(fx.foe);
    push_attack_hit(&mut fx.world, fx.hero, fx.foe, 10);
    fx.step(1);
    let dmg_front = hp_before2 - fx.hp(fx.foe);
    assert!(
        dmg_behind > dmg_front,
        "backstab from behind ({dmg_behind:?}) must exceed frontal hit ({dmg_front:?})"
    );

    // Backstab adds +10% Item Potency at L1.
    fx.world.transform.get_mut(fx.foe).unwrap().facing = Angle { brads: 0 };
    assert_eq!(
        fx.world
            .backstab_potency(fx.hero, fx.foe, bota_core::ItemPotency::FULL)
            .basis_points(),
        11_000
    );

    // Break disables Backstab.
    fx.world.put_modifier(
        fx.hero,
        Modifier::new(ModifierKind::Broken, Some(fx.foe), None, Some(60)),
    );
    let hp_broken = fx.hp(fx.foe);
    push_attack_hit(&mut fx.world, fx.hero, fx.foe, 10);
    fx.step(1);
    assert_eq!(
        hp_broken - fx.hp(fx.foe),
        dmg_front,
        "Break must disable Backstab bonus damage"
    );
    fx.world
        .modifiers
        .get_mut(fx.hero)
        .unwrap()
        .0
        .retain(|m| m.kind != ModifierKind::Broken);

    // Illusion deals NO Backstab bonus damage.
    fx.world.put_modifier(
        fx.hero,
        Modifier::new(ModifierKind::Illusion, Some(fx.hero), None, None),
    );
    let hp_illu = fx.hp(fx.foe);
    push_attack_hit(&mut fx.world, fx.hero, fx.foe, 10);
    fx.step(1);
    assert_eq!(
        hp_illu - fx.hp(fx.foe),
        dmg_front,
        "illusion must not deal Backstab bonus damage"
    );
    fx.world
        .modifiers
        .get_mut(fx.hero)
        .unwrap()
        .0
        .retain(|m| m.kind != ModifierKind::Illusion);

    // Allied deny deals 30% Backstab effectiveness.
    let ally_creep = fx.world.spawn_unit(
        &bota_core::MELEE_CREEP,
        Team::Radiant,
        fx.mid + Vec2::from_ints(80, 0),
    );
    fx.world.transform.get_mut(ally_creep).unwrap().facing = Angle { brads: 0 };
    fx.world.refresh_stats();
    let creep_hp = fx.hp(ally_creep);
    push_attack_hit(&mut fx.world, fx.hero, ally_creep, 10);
    fx.step(1);
    assert!(
        creep_hp - fx.hp(ally_creep) > Fixed::from_int(10),
        "allied deny from behind must trigger 30% Backstab damage"
    );

    // L20 talent BackstabMultiplier increases Backstab damage.
    fx.world.transform.get_mut(fx.foe).unwrap().facing = Angle { brads: 0 };
    grant_talent(&mut fx.world, fx.hero, Talent::BackstabMultiplier);
    let hp_tal = fx.hp(fx.foe);
    push_attack_hit(&mut fx.world, fx.hero, fx.foe, 10);
    fx.step(1);
    assert!(
        hp_tal - fx.hp(fx.foe) > dmg_behind,
        "L20 BackstabMultiplier must increase Backstab damage"
    );
}

#[test]
fn smoke_screen_silences_blinds_respects_debuff_immunity_talents_and_shard() {
    let mut fx = riki_fixture(250);
    fx.set_level_and_skills(fx.hero, 7, [4, 0, 0, 0]);
    let enemy_pos = fx.world.pos(fx.foe).unwrap();
    let base_armor = stats_of(&fx.world, fx.foe).armor;

    // Cast Smoke Screen at enemy.
    fx.cast(0, SMOKE, Target::Pos(enemy_pos));
    fx.step(12);

    assert!(fx.world.silenced(fx.foe), "Smoke Screen silences enemies");
    assert_eq!(
        stats_of(&fx.world, fx.foe).blind,
        Odds::percent(70),
        "L4 Smoke Screen applies 70% blind"
    );
    assert_eq!(
        stats_of(&fx.world, fx.foe).armor,
        base_armor,
        "no armor reduction without Shard"
    );

    // Undispellable while standing in cloud.
    fx.world
        .dispel(fx.foe, Dispel::Debuffs, DispelPower::Strong);
    fx.step(1);
    assert!(fx.world.silenced(fx.foe), "Smoke Screen is undispellable");

    // Shard adds -5 armor reduction AND blocks enemy's ally from targeting them.
    fx.world.abilities.get_mut(fx.hero).unwrap().slots[SMOKE as usize].cooldown = 0;
    grant_shard(&mut fx.world, fx.hero);
    fx.cast(0, SMOKE, Target::Pos(enemy_pos));
    fx.step(12);
    assert_eq!(
        stats_of(&fx.world, fx.foe).armor,
        base_armor - Fixed::from_int(5),
        "Shard Smoke Screen reduces enemy armor by 5"
    );
    assert!(
        fx.world.blocks_ally_targeting(fx.foe),
        "Shard Smoke Screen blocks ally targeting"
    );
    // Enemy ally trying to cast an ally-targeted ability (Blink Strike) is rejected.
    let enemy_riki = fx.spawn_seated(2, Team::Dire, HeroId::RIKI, (450, 100));
    fx.set_level_and_skills(enemy_riki, 1, [0, 1, 0, 0]);
    let res = fx.world.check_order(
        SlotId(2),
        None,
        &Order::Cast {
            slot: bota_proto::AbilitySlot(BLINK),
            target: Target::Unit(wire_id(fx.foe)),
        },
        false,
    );
    assert_eq!(
        res,
        Err(RejectReason::WrongTargetKind),
        "ally cannot target enemy inside Shard Smoke Screen"
    );

    // L15 talent reduces Smoke Screen cooldown by 3s (13s -> 10s).
    grant_talent(&mut fx.world, fx.hero, Talent::SmokeScreenCooldown);
    assert_eq!(
        fx.world
            .ability_cooldown(fx.hero, bota_proto::AbilityId::SMOKE_SCREEN, 4),
        10 * rules::TICKS_PER_SECOND
    );

    // L10 talent widens radius from 400 to 450.
    grant_talent(&mut fx.world, fx.hero, Talent::SmokeScreenRadius);
    assert_eq!(
        fx.world
            .talented(fx.hero, rules::SMOKE_SCREEN_RADIUS_VALUE, 3)
            .int(),
        450
    );

    // Debuff immunity blocks Smoke Screen.
    fx.step(200);
    assert!(!fx.world.silenced(fx.foe), "cloud expired");
    fx.world.put_modifier(
        fx.foe,
        Modifier::new(ModifierKind::SpellImmunity, Some(fx.foe), None, Some(150)),
    );
    fx.world.refresh_stats();
    fx.world.abilities.get_mut(fx.hero).unwrap().slots[SMOKE as usize].cooldown = 0;
    fx.cast(0, SMOKE, Target::Pos(enemy_pos));
    fx.step(12);
    assert!(
        !fx.world.silenced(fx.foe),
        "Smoke Screen does not pierce debuff immunity"
    );
}

#[test]
fn blink_strike_teleports_behind_enemy_and_ally_with_talents_and_pierces_immunity() {
    let mut fx = riki_fixture(500);
    fx.set_level_and_skills(fx.hero, 7, [0, 4, 0, 0]);
    fx.world.transform.get_mut(fx.foe).unwrap().facing = Angle { brads: 0 };
    fx.world.refresh_stats();

    // Disabled by Root.
    fx.world.put_modifier(
        fx.hero,
        Modifier::new(ModifierKind::Rooted, Some(fx.foe), None, Some(30)),
    );
    assert_eq!(
        fx.world.check_order(
            SlotId(0),
            None,
            &Order::Cast {
                slot: bota_proto::AbilitySlot(BLINK),
                target: Target::Unit(wire_id(fx.foe)),
            },
            false,
        ),
        Err(RejectReason::Disabled),
        "Blink Strike is disabled by Root"
    );
    fx.world
        .modifiers
        .get_mut(fx.hero)
        .unwrap()
        .0
        .retain(|m| m.kind != ModifierKind::Rooted);

    // Cast on Debuff-Immune enemy -> pierces immunity, teleports behind, deals damage + 100% slow.
    fx.world.put_modifier(
        fx.foe,
        Modifier::new(ModifierKind::SpellImmunity, Some(fx.foe), None, Some(120)),
    );
    fx.world.refresh_stats();
    let hp_before = fx.hp(fx.foe);
    fx.cast(0, BLINK, Target::Unit(wire_id(fx.foe)));
    fx.step(10);
    assert!(
        fx.world.is_backstab_angle(fx.hero, fx.foe),
        "Riki teleports behind enemy's facing"
    );
    assert!(
        fx.hp(fx.foe) < hp_before,
        "Blink Strike deals bonus damage + attack + Backstab through debuff immunity"
    );
    assert!(
        fx.has_modifier(fx.foe, |h| h.kind.effect_id()
            == EffectId::RIKI_BLINKSTRIKE_SLOW),
        "Blink Strike applies slow debuff"
    );

    // Ally jump: teleports behind ally, deals NO damage, does NOT break Cloak and Dagger!
    fx.world.transform.get_mut(fx.foe).unwrap().pos = fx.mid + Vec2::from_ints(2000, 0);
    fx.order(
        0,
        Order::Move {
            target: Target::None,
        },
    );
    fx.set_level_and_skills(fx.hero, 18, [0, 4, 0, 3]);
    fx.step(70);
    assert!(
        stats_of(&fx.world, fx.hero).hides,
        "Riki faded into Cloak and Dagger invisibility"
    );
    let ally = fx.spawn_seated(2, Team::Radiant, HeroId::SVEN, (200, 200));
    let ally_hp = fx.hp(ally);
    fx.world.abilities.get_mut(fx.hero).unwrap().slots[BLINK as usize].cooldown = 0;
    fx.cast(0, BLINK, Target::Unit(wire_id(ally)));
    fx.step(14);
    assert_eq!(fx.hp(ally), ally_hp, "ally jump deals no damage");
    assert!(
        stats_of(&fx.world, fx.hero).hides,
        "ally Blink Strike does not break Cloak and Dagger invisibility"
    );

    // L20 cooldown (-1s: 4s -> 3s) and L25 cast range (+500: 900 -> 1400).
    grant_talent(&mut fx.world, fx.hero, Talent::BlinkStrikeCooldown);
    grant_talent(&mut fx.world, fx.hero, Talent::BlinkStrikeCastRange);
    assert_eq!(
        fx.world
            .ability_cooldown(fx.hero, bota_proto::AbilityId::BLINK_STRIKE, 4),
        3 * rules::TICKS_PER_SECOND
    );
    assert_eq!(
        fx.world
            .ability_cast_range(fx.hero, bota_proto::AbilityId::BLINK_STRIKE, 4, false),
        1400
    );

    // Live 7.42 fidelity: Blink Strike lands 55u behind target's facing and performs ONE
    // single combined instant attack (`attack_damage + bonus_damage`, NOT spell-amped, no separate spell hit).
    let mut fx2 = riki_fixture(300);
    fx2.set_level_and_skills(fx2.hero, 7, [0, 4, 0, 0]);
    fx2.world.transform.get_mut(fx2.foe).unwrap().facing = Angle { brads: 0 };
    let foe_pos = fx2.world.pos(fx2.foe).unwrap();
    fx2.world.stats.get_mut(fx2.hero).unwrap().spell_amp_pct = 50;
    let base_atk = stats_of(&fx2.world, fx2.hero).damage;
    fx2.world.hits.clear();
    assert!(
        fx2.world
            .cast_blink_strike(fx2.hero, 3, Target::Unit(wire_id(fx2.foe)),)
    );
    let riki_land = fx2.world.pos(fx2.hero).unwrap();
    assert_eq!(
        riki_land,
        foe_pos - Vec2::from_ints(55, 0),
        "Blink Strike lands exact 55u behind target facing"
    );
    assert_eq!(rules::BLINK_STRIKE_BEHIND_OFFSET, 55);
    assert_eq!(
        fx2.world.hits.len(),
        1,
        "Blink Strike must queue exactly one combined attack hit (no separate spell hit)"
    );
    let hit = &fx2.world.hits[0];
    assert!(hit.attack && !hit.spell && hit.inflictor.is_none());
    assert_eq!(
        hit.amount,
        base_atk + 55, // riki_blink_strike bonus_damage at rank 4
        "combined Blink Strike attack equals attack_damage + bonus_damage"
    );
    assert_eq!(
        hit.damage_amp_bp,
        rules::NOMINAL_BP,
        "Blink Strike combined attack must not scale with spell amplification"
    );
}

#[test]
fn tricks_of_the_trade_phases_out_strikes_from_behind_allows_smoke_and_scepter_pocket() {
    let mut fx = riki_fixture(150);
    fx.set_level_and_skills(fx.hero, 7, [1, 0, 4, 0]);
    // Enemy faces directly towards Riki — Tricks still backstabs!
    let riki_pos = fx.world.pos(fx.hero).unwrap();
    let enemy_pos = fx.world.pos(fx.foe).unwrap();
    fx.world.transform.get_mut(fx.foe).unwrap().facing = facing_towards(enemy_pos, riki_pos);
    let hp_before = fx.hp(fx.foe);

    fx.cast(0, TRICKS, Target::Pos(enemy_pos));
    fx.step(12);
    assert!(
        fx.wears(fx.hero, ModifierKind::TricksOfTheTradePhase),
        "Riki phased out during Tricks of the Trade"
    );
    assert_eq!(
        fx.world.riki.tricks[0].interval_ticks, 20,
        "pre-Scepter Tricks spaces 4 waves over 60t at 20t intervals"
    );
    let rs = stats_of(&fx.world, fx.hero);
    assert!(rs.invulnerable && rs.hides && rs.true_sight_immune);

    // Cast Smoke Screen DURING Tricks of the Trade -> must NOT cancel Tricks!
    fx.cast(0, SMOKE, Target::Pos(enemy_pos));
    fx.step(5);
    assert!(
        fx.wears(fx.hero, ModifierKind::TricksOfTheTradePhase),
        "Smoke Screen during Tricks must not cancel Tricks channel"
    );
    assert!(fx.world.silenced(fx.foe), "Smoke Screen took effect");

    // Finish the 2.0s channel -> enemy took 4 waves of damage + Backstab.
    fx.step(60);
    assert!(
        !fx.wears(fx.hero, ModifierKind::TricksOfTheTradePhase),
        "phase-out ends when channel finishes"
    );
    assert!(
        fx.hp(fx.foe) < hp_before - Fixed::from_int(300),
        "4 waves of L4 Tricks + Backstab dealt heavy damage"
    );

    // L25 cooldown (-4s: 12s -> 8s).
    grant_talent(&mut fx.world, fx.hero, Talent::TricksOfTheTradeCooldown);
    assert_eq!(
        fx.world
            .ability_cooldown(fx.hero, bota_proto::AbilityId::TRICKS_OF_THE_TRADE, 4),
        8 * rules::TICKS_PER_SECOND
    );

    // Scepter: cast range 900, target allied hero -> hides inside ally, +15% MS, 3.0s channel.
    grant_scepter(&mut fx.world, fx.hero);
    assert_eq!(
        fx.world.ability_cast_range(
            fx.hero,
            bota_proto::AbilityId::TRICKS_OF_THE_TRADE,
            4,
            false
        ),
        900
    );
    assert_eq!(
        fx.world.tricks_duration_ticks(fx.hero),
        90,
        "Scepter extends Tricks duration to 3.0s"
    );
    let ally = fx.spawn_seated(2, Team::Radiant, HeroId::SVEN, (300, 0));
    fx.world.abilities.get_mut(fx.hero).unwrap().slots[TRICKS as usize].cooldown = 0;
    fx.cast(0, TRICKS, Target::Unit(wire_id(ally)));
    fx.step(12);
    assert!(
        fx.wears(fx.hero, ModifierKind::TricksOfTheTradePhase),
        "Riki phased inside ally"
    );
    assert_eq!(
        fx.world.riki.tricks[0].interval_ticks, 18,
        "post-Scepter Tricks spaces 6 waves over 90t at 18t intervals"
    );
    // Sven 325 * 1.15 (scepter_movespeed 15).
    assert_eq!(
        stats_of(&fx.world, ally).move_speed,
        Fixed::from_ratio(37_375, 100),
        "Scepter pocket grants ally +15% movement speed"
    );
    // Moving ally moves Riki with them!
    let moved = fx.world.pos(ally).unwrap() + Vec2::from_ints(150, 0);
    fx.world.transform.get_mut(ally).unwrap().pos = moved;
    fx.step(2);
    assert_eq!(
        fx.world.pos(fx.hero).unwrap(),
        moved,
        "Riki follows pocket host ally"
    );
}

#[test]
fn cloak_and_dagger_fades_invis_breaks_only_on_attack_talent_ms_break_and_bonus_xp() {
    let mut fx = riki_fixture(900);
    fx.world.all_vision = false;
    fx.set_level_and_skills(fx.hero, 18, [1, 0, 0, 3]); // 2.0s fade = 60 ticks, +300 kill XP
    let base_ms = stats_of(&fx.world, fx.hero).move_speed;

    // Not yet invisible after 30 ticks.
    fx.step(30);
    assert!(!stats_of(&fx.world, fx.hero).hides, "still fading at 1.0s");

    // Invisible after 60 ticks total.
    fx.step(35);
    assert!(
        stats_of(&fx.world, fx.hero).hides,
        "invisible after 2.0s fade"
    );
    assert!(
        !fx.world.shows(Team::Dire, fx.hero),
        "enemy team cannot see invisible Riki without True Sight"
    );

    // L10 talent grants +10% MS while invisible.
    grant_talent(&mut fx.world, fx.hero, Talent::CloakAndDaggerMoveSpeed);
    fx.step(2);
    // Riki 315 * 1.10 (invis_movespeed_bonus_percent 10).
    assert_eq!(
        stats_of(&fx.world, fx.hero).move_speed,
        Fixed::from_ratio(3465, 10),
        "L10 talent grants +10% MS while invisible"
    );

    // Casting Smoke Screen does NOT break Cloak and Dagger invisibility.
    let target_pos = fx.world.pos(fx.hero).unwrap() + Vec2::from_ints(300, 0);
    fx.cast(0, SMOKE, Target::Pos(target_pos));
    fx.step(10);
    assert!(
        stats_of(&fx.world, fx.hero).hides,
        "casting Smoke Screen must not break Cloak and Dagger invisibility"
    );

    // Break reveals Riki and disables the MS bonus.
    fx.world.put_modifier(
        fx.hero,
        Modifier::new(ModifierKind::Broken, Some(fx.foe), None, Some(20)),
    );
    fx.step(1);
    assert!(!stats_of(&fx.world, fx.hero).hides, "Break reveals Riki");
    assert_eq!(
        stats_of(&fx.world, fx.hero).move_speed,
        base_ms,
        "Break disables invisible MS bonus"
    );
    fx.step(25);
    assert!(
        stats_of(&fx.world, fx.hero).hides,
        "invis resumes after Break"
    );

    // Attacking breaks Cloak and Dagger and restarts fade delay.
    fx.world.reveal_from_attack(fx.hero, fx.foe);
    assert!(
        !stats_of(&fx.world, fx.hero).hides,
        "attacking breaks Cloak and Dagger"
    );

    // Bonus XP on hero kill (+300 at R level 3).
    let xp_before = fx.world.seats[0].xp;
    let base_kill_xp = bota_core::hero_kill_xp(fx.world.seats[1].xp, 0, 1);
    let mut events = Vec::new();
    fx.world.pay_for(fx.foe, Some(fx.hero), &mut events);
    assert_eq!(
        fx.world.seats[0].xp - xp_before,
        base_kill_xp + 300,
        "Riki gains +300 bonus XP on hero kill at Cloak and Dagger L3"
    );
}

#[test]
fn tricks_of_the_trade_and_blink_strike_trigger_on_hit_item_procs() {
    let mut fx = riki_fixture(150);
    fx.set_level_and_skills(fx.hero, 18, [0, 4, 4, 0]);
    fx.set_level_and_skills(fx.foe, 25, [0, 0, 0, 0]);
    fx.world.immortal_heroes = true;

    // Equip Diffusal Blade, Desolator, Morbid Mask (Lifesteal), Daedalus (Crit), Skull Basher (Bash).
    give_item(&mut fx.world, fx.hero, SlotId(0), ItemId::DIFFUSAL_BLADE);
    give_item(&mut fx.world, fx.hero, SlotId(0), ItemId::DESOLATOR);
    give_item(&mut fx.world, fx.hero, SlotId(0), ItemId::MORBID_MASK);
    give_item(&mut fx.world, fx.hero, SlotId(0), ItemId::DAEDALUS);
    give_item(&mut fx.world, fx.hero, SlotId(0), ItemId::SKULL_BASHER);

    let foe_armor_before = stats_of(&fx.world, fx.foe).armor;
    let foe_mana_before = fx.world.mana.get(fx.foe).expect("foe mana").mana;
    // Lower Riki's HP so lifesteal heal is clearly measurable.
    fx.world.health.get_mut(fx.hero).expect("riki hp").hp = Fixed::from_int(300);
    let riki_hp_before = fx.hp(fx.hero);

    let enemy_pos = fx.world.pos(fx.foe).expect("foe pos");
    let mut saw_crit = false;
    let mut saw_bash = false;
    let mut saw_deso = false;

    // Run 3 Tricks of the Trade channels (12 instant attacks) so PRD guarantees Crit (30%) and Bash (25%).
    for _ in 0..3 {
        fx.world.abilities.get_mut(fx.hero).unwrap().slots[TRICKS as usize].cooldown = 0;
        fx.world.mana.get_mut(fx.hero).unwrap().mana = Fixed::from_int(500);
        fx.cast(0, TRICKS, Target::Pos(enemy_pos));
        for _ in 0..75 {
            let events = fx.world.advance_trusted(&[]);
            for ev in &events {
                if let Event::Fact {
                    kind:
                        EventKind::Damaged {
                            source: Some(src),
                            target,
                            critical: true,
                            ..
                        },
                    ..
                } = ev
                    && *src == wire_id(fx.hero)
                    && *target == wire_id(fx.foe)
                {
                    saw_crit = true;
                }
            }
            if fx.world.held(fx.foe) {
                saw_bash = true;
            }
            if stats_of(&fx.world, fx.foe).armor < foe_armor_before {
                saw_deso = true;
            }
        }
    }

    let foe_mana_after = fx.world.mana.get(fx.foe).expect("foe mana").mana;
    assert!(
        foe_mana_after < foe_mana_before,
        "Tricks of the Trade must trigger Diffusal Blade mana burn ({foe_mana_before:?} -> {foe_mana_after:?})"
    );
    assert!(
        saw_deso,
        "Tricks of the Trade must trigger Desolator armor corruption"
    );
    assert!(
        fx.hp(fx.hero) > riki_hp_before + Fixed::from_int(150),
        "Tricks of the Trade must trigger Lifesteal heal ({riki_hp_before:?} -> {:?})",
        fx.hp(fx.hero)
    );
    assert!(
        saw_crit,
        "Tricks of the Trade must trigger Daedalus critical strike"
    );
    assert!(
        saw_bash,
        "Tricks of the Trade must trigger Skull Basher stun"
    );

    // Blink Strike also triggers on-hit item procs (Diffusal mana burn + Desolator corruption).
    let mut fx2 = riki_fixture(300);
    fx2.set_level_and_skills(fx2.hero, 12, [0, 4, 0, 0]);
    give_item(&mut fx2.world, fx2.hero, SlotId(0), ItemId::DIFFUSAL_BLADE);
    give_item(&mut fx2.world, fx2.hero, SlotId(0), ItemId::DESOLATOR);
    let armor0 = stats_of(&fx2.world, fx2.foe).armor;
    let mana0 = fx2.world.mana.get(fx2.foe).expect("foe mana").mana;
    fx2.cast(0, BLINK, Target::Unit(wire_id(fx2.foe)));
    fx2.step(12);
    assert!(
        fx2.world.mana.get(fx2.foe).expect("foe mana").mana < mana0,
        "Blink Strike must trigger Diffusal Blade mana burn"
    );
    assert!(
        stats_of(&fx2.world, fx2.foe).armor < armor0,
        "Blink Strike must trigger Desolator armor corruption"
    );
}

#[test]
fn cloak_and_dagger_grants_fifty_bonus_xp_for_an_assist() {
    let mut fx = riki_fixture(300);
    fx.set_level_and_skills(fx.hero, 6, [0, 0, 0, 1]);
    fx.world.seats[1].note_hurt_by(SlotId(0), fx.world.tick);
    let before = fx.world.seats[0].xp;
    fx.world
        .award_cloak_and_dagger_xp(Some(1), Team::Radiant, None, &mut Vec::new());
    assert_eq!(fx.world.seats[0].xp - before, 50);
}

#[test]
fn cloak_fade_accepts_an_untrained_rank() {
    assert_eq!(
        crate::game::World::cloak_fade(0),
        crate::game::World::cloak_fade(1)
    );
}

/// Eldwurm's Edda lifts Smoke Screen and Blink Strike to a fifth rank, the zero-based rank `4`
/// their tables' guards admit: both still go out at that rank.
#[test]
fn smoke_screen_and_blink_strike_cast_at_eldwurms_edda_rank() {
    use bota_proto::AbilityId;

    let mut fx = riki_fixture(250);
    fx.set_level_and_skills(fx.hero, 7, [4, 0, 0, 0]);
    super::hero_harness::consume_edda(&mut fx.world, fx.hero, AbilityId::SMOKE_SCREEN);
    let enemy_pos = fx.world.pos(fx.foe).unwrap();
    fx.cast(0, SMOKE, Target::Pos(enemy_pos));
    fx.step(12);
    assert!(fx.world.silenced(fx.foe), "Edda's Smoke Screen lands");

    let mut fx = riki_fixture(400);
    fx.set_level_and_skills(fx.hero, 7, [0, 4, 0, 0]);
    super::hero_harness::consume_edda(&mut fx.world, fx.hero, AbilityId::BLINK_STRIKE);
    let hp_before = fx.hp(fx.foe);
    fx.cast(0, BLINK, Target::Unit(wire_id(fx.foe)));
    fx.step(10);
    assert!(
        fx.world.is_backstab_angle(fx.hero, fx.foe),
        "Edda's Blink Strike carries Riki behind the foe"
    );
    assert!(fx.hp(fx.foe) < hp_before, "and strikes it");
}
