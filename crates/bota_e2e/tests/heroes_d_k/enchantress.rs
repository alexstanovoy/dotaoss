//! Black-box causal end-to-end tests for Enchantress (`npc_dota_hero_enchantress`, Dota 7.42a).

use bota_core::NeutralKind;
use bota_proto::{
    AbilityId, DraftedKit, EffectId, EventKind, Fixed, HeroId, Inflictor, ItemId, SlotId,
    StatusFlags, TalentSlot, Team, UnitKind, Vec2,
};
use bota_testkit::{
    ARENA_WEST, ScenarioBuilder, SeatSpec, TestServer, arena_east, arena_offset, ms, secs,
};

#[test]
fn enchantress_spawn_stats_and_rabblerouser_innate() {
    let (s, [ench, _sd]) = TestServer::arena_duel(HeroId::ENCHANTRESS, HeroId::SHADOW_DEMON);
    let v = s.view(ench);
    assert_eq!(v.attributes.strength, Fixed::from_int(17));
    assert_eq!(v.attributes.agility, Fixed::from_int(19));
    assert_eq!(v.attributes.intelligence, Fixed::from_int(22));
    assert_eq!(v.move_speed, Fixed::from_int(320));
    assert_eq!(v.attack_range, Fixed::from_int(575));

    // Rabble-Rouser amps real Team::Neutral camp creep damage vs enemy hero by 4% * hero_level (L20 = +80%),
    // suppressed by Break.
    let (mut s, [ench, sd]) = ScenarioBuilder::new()
        .arena_defaults()
        .at_game_time(60)
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::ENCHANTRESS).at(ARENA_WEST),
            SeatSpec::dire(HeroId::SHADOW_DEMON).at(arena_east(1200)),
        ])
        .build();
    let (neutral, camp_pos) = s.spawn_camp_neutral(ench, NeutralKind::Kobold);
    s.hero(ench)
        .level(20)
        .at(camp_pos + Vec2::from_ints(500, 0))
        .disarm_self(secs(30.0));
    s.hero(sd)
        .level(10)
        .at(camp_pos + Vec2::from_ints(110, 0))
        .skills(&[(AbilityId::DEMONIC_PURGE, 1)])
        .scepter();
    let mark1 = s.checkpoint();
    // Attack once to aggro the wild camp neutrals, then disarm SD so the camp hits back cleanly.
    s.hero(sd).attack(neutral).until_hit();
    s.hero(sd).stop().disarm_self(secs(30.0));
    s.wait_until(secs(3.0), "wild camp neutral hits Shadow Demon", |s| {
        s.events_for(sd).since(mark1).damaged(sd).by_attack().any()
    });
    // Record the specific wild neutral attacker and its L20 Rabble-Rouser (+80%) hit damage.
    let (attacker_id, amped) = s
        .events_for(sd)
        .since(mark1)
        .all()
        .find_map(|e| match e.kind {
            EventKind::Damaged {
                source: Some(src),
                amount,
                inflictor: None,
                ..
            } if amount > 0 => Some((src, amount)),
            _ => None,
        })
        .expect("wild neutral hit");

    // Break Enchantress -> that exact same wild neutral's attack damage drops back to unamped baseline.
    s.hero(sd)
        .cast_on(AbilityId::DEMONIC_PURGE, ench)
        .until_cast();
    s.wait_for_status(ench, StatusFlags::BROKEN, secs(2.0));
    let mark2 = s.checkpoint();
    s.wait_until(
        secs(3.0),
        "same wild neutral hits Shadow Demon under Break",
        |s| {
            s.events_for(sd)
                .since(mark2)
                .damaged(sd)
                .by_source(attacker_id)
                .by_attack()
                .any()
        },
    );
    let broken = s
        .events_for(sd)
        .since(mark2)
        .damaged(sd)
        .by_source(attacker_id)
        .by_attack()
        .amounts()[0];
    assert!(
        amped > broken + 4,
        "L20 Rabble-Rouser (+80%) must amp neutral damage vs Break (amped={amped}, broken={broken})"
    );
}

#[test]
fn manual_impetus_winds_up_and_pays_on_release_even_when_the_attack_misses() {
    let (mut s, [ench, wr]) = TestServer::arena_duel(HeroId::ENCHANTRESS, HeroId::WINDRUNNER);
    s.hero(ench)
        .level(7)
        .skills(&[(AbilityId::IMPETUS, 3)])
        .face_toward(wr);
    s.hero(wr)
        .at(arena_east(500))
        .skills(&[(AbilityId::WINDRUN, 4)])
        .disarm_self(secs(15.0))
        .cast(AbilityId::WINDRUN)
        .until_effect(wr, EffectId::WINDRUN);

    // Canceling windup spends zero mana and zero cooldown.
    let mana0 = s.view(ench).mana;
    s.hero(ench).cast_on(AbilityId::IMPETUS, wr);
    s.advance(ms(100));
    s.hero(ench).stop();
    s.advance(ms(500));
    assert_eq!(s.view(ench).mana, mana0);
    assert!(s.view(ench).ability_ready(AbilityId::IMPETUS));

    // Completing release against 100% evasion misses (0 Impetus damage) yet spends mana and cooldown.
    let mark = s.checkpoint();
    s.hero(ench).cast_on(AbilityId::IMPETUS, wr).until_cast();
    s.wait_until(secs(1.5), "Impetus misses against Windrun", |s| {
        s.events_for(ench)
            .since(mark)
            .find(|e| matches!(e, EventKind::Missed { .. }))
            .is_some()
    });
    assert_eq!(
        s.ability_damage_since(ench, mark, AbilityId::IMPETUS, wr),
        0
    );
    assert!(s.view(ench).mana < mana0);
    assert!(!s.view(ench).ability_ready(AbilityId::IMPETUS));
}

#[test]
fn impetus_doubles_only_against_illusions() {
    let (mut s, [ench, foe]) = TestServer::arena_duel(HeroId::ENCHANTRESS, HeroId::PUDGE);
    s.hero(ench).level(12).skills(&[(AbilityId::IMPETUS, 4)]);
    s.hero(foe)
        .at(arena_east(1200))
        .item(ItemId::MANTA)
        .disarm_self(secs(15.0));

    // Regular creep at 500u takes 20% * 500 = 100 Pure Impetus damage.
    let creep = s.spawn_demo_melee_creep(ench, Team::Dire, arena_east(500));
    s.unit(creep).stop().disarm_self(secs(10.0));
    let mark1 = s.checkpoint();
    s.hero(ench).cast_on(AbilityId::IMPETUS, creep).until_hit();
    let creep_imp = s
        .events_for(ench)
        .since(mark1)
        .damaged_unit(creep.id())
        .by(Inflictor::Ability(AbilityId::IMPETUS))
        .total();
    assert_eq!(creep_imp, 100);

    s.hero(ench).destroy(creep);
    // Manta illusion at 500u takes 2x = 200 Pure Impetus damage.
    s.hero(foe).use_item(ItemId::MANTA).until_cast();
    s.wait_until(secs(1.0), "Manta illusions spawn", |s| {
        !s.illusions_on_team(foe, Team::Dire).is_empty()
    });
    let illu = s.illusions_on_team(foe, Team::Dire)[0];
    // Root before teleporting so the illusion stays at exact 500u during projectile flight.
    s.unit(illu)
        .root_self(secs(10.0))
        .at(arena_east(500))
        .disarm_self(secs(10.0));
    s.hero(foe).at(arena_east(1200));
    // Resolve the illusion's wire handle from Enchantress's view (illusions obfuscate IDs across teams).
    let seen_illu = s.require_unit(ench, |u| {
        u.team == Team::Dire
            && u.kind == UnitKind::Hero
            && u.pos.within(arena_east(500), Fixed::from_int(60))
    });
    s.hero(ench).refresh();
    let mark2 = s.checkpoint();
    s.hero(ench)
        .cast_on(AbilityId::IMPETUS, seen_illu)
        .until_hit();
    let illu_imp = s
        .events_for(foe)
        .since(mark2)
        .damaged_unit(illu.id())
        .by(Inflictor::Ability(AbilityId::IMPETUS))
        .total();
    // 500u * 20% = 100 base * 2 (Impetus 2x illusion bonus) * 3 (Manta melee 300% incoming) = 600.
    assert_eq!(illu_imp, 600);
}

#[test]
fn enchant_hero_dispel_slow_range_bonus_bkb_and_linkens() {
    let (mut s, [ench, foe]) = TestServer::arena_duel(HeroId::ENCHANTRESS, HeroId::PUDGE);
    s.hero(ench).level(20).skills(&[(AbilityId::ENCHANT, 1)]);
    assert_eq!(s.view(ench).ability(AbilityId::ENCHANT).range, Some(500));
    s.hero(ench).skills(&[(AbilityId::ENCHANT, 3)]);

    // Give foe a dispellable buff (Phase Boots), cast Enchant at 750u (rank-4 800u range) without walking
    // -> dispels buff and slows 60%.
    s.hero(foe)
        .at(arena_east(750))
        .item("item_phase_boots")
        .disarm_self(secs(20.0))
        .use_item("item_phase_boots")
        .until_cast();
    let ms_hasted = s.view(foe).move_speed;
    let ench_pos0 = s.view(ench).pos;
    s.hero(ench)
        .cast_on(AbilityId::ENCHANT, foe)
        .until_effect(foe, EffectId::ENCHANT_SLOW);
    assert_eq!(
        s.view(ench).pos,
        ench_pos0,
        "Rank-4 Enchant (800u) casts at 750u without walking"
    );
    assert!(s.view(foe).move_speed < ms_hasted);
    // Enchantress can attack Enchant-slowed foe from 750u (575 base + 200 bonus = 775u) without walking.
    let start = s.view(ench).pos;
    s.hero(ench).attack(foe).until_hit();
    assert_eq!(s.view(ench).pos, start);

    // Enchant self-talents: L10R (+5 armor), L15R (+30 AS), L20L (+200 HP / +30 dmg).
    let pre = s.view(ench).as_view().clone();
    s.hero(ench)
        .talent(TalentSlot(1))
        .talent(TalentSlot(3))
        .talent(TalentSlot(4));
    let post = s.view(ench);
    assert_eq!(post.armor - pre.armor, Fixed::from_int(5));
    assert_eq!(post.attack_speed - pre.attack_speed, 30);
    assert_eq!(post.max_hp - pre.max_hp, 200);
    assert_eq!(post.attack_damage - pre.attack_damage, 30);

    // Linken's Sphere blocks Enchant.
    s.wait_for_effect_end(foe, EffectId::ENCHANT_SLOW, secs(6.0));
    s.hero(foe).item(ItemId::LINKENS_SPHERE);
    s.hero(ench)
        .refresh()
        .cast_on(AbilityId::ENCHANT, foe)
        .until_cast();
    assert!(!s.view(foe).has_effect(EffectId::ENCHANT_SLOW));
}

#[test]
fn enchant_creep_domination_bonus_stats_and_scepter_cap() {
    let (mut s, [ench, foe]) = TestServer::arena_duel(HeroId::ENCHANTRESS, HeroId::PUDGE);
    s.hero(ench).level(7).skills(&[(AbilityId::ENCHANT, 4)]);
    s.hero(foe).at(arena_east(900)).disarm_self(secs(20.0));
    let c1 = s.spawn_demo_melee_creep(ench, Team::Dire, arena_east(200));
    let c2 = s.spawn_demo_melee_creep(ench, Team::Dire, arena_east(250));
    s.unit(c1).disarm_self(secs(20.0));
    s.unit(c2).disarm_self(secs(20.0));
    let hp0 = s.unit_view(c1).max_hp;
    let dmg0 = s.unit_view(c1).attack_damage;

    s.hero(ench).cast_on(AbilityId::ENCHANT, c1).until_cast();
    assert_eq!(s.unit_view(c1).team, Team::Radiant);
    assert!(s.unit_view(c1).has_effect(EffectId::ENCHANT_DOMINATE));
    assert_eq!(s.unit_view(c1).max_hp, hp0 + 400);
    assert_eq!(s.unit_view(c1).attack_damage, dmg0 + 60);

    // Without Scepter, cap is 1: enchanting c2 kills c1.
    s.hero(ench)
        .refresh()
        .cast_on(AbilityId::ENCHANT, c2)
        .until_cast();
    assert!(s.try_unit_view(c1).is_none());
    assert!(s.try_unit_view(c2).is_some());

    // With Scepter, cap is 2: both c2 and c3 stay alive.
    s.hero(ench).scepter().refresh();
    let c3 = s.spawn_demo_melee_creep(ench, Team::Dire, arena_east(300));
    s.unit(c3).disarm_self(secs(20.0));
    s.hero(ench).cast_on(AbilityId::ENCHANT, c3).until_cast();
    assert!(s.try_unit_view(c2).is_some() && s.try_unit_view(c3).is_some());
}

#[test]
fn natures_attendants_heals_damaged_allies_and_talents() {
    let (mut s, [ench, foe]) = TestServer::arena_duel(HeroId::ENCHANTRESS, HeroId::PUDGE);
    s.hero(ench)
        .level(10)
        .skills(&[(AbilityId::NATURES_ATTENDANTS, 4)])
        .talent(TalentSlot(0))
        .set_pools(25, 100);
    s.hero(foe).at(arena_east(900));
    let ms0 = s.view(ench).move_speed;
    let hp0 = s.view(ench).hp;

    s.hero(ench)
        .cast(AbilityId::NATURES_ATTENDANTS)
        .until_cast();
    assert!(s.view(ench).has_effect(EffectId::NATURES_ATTENDANTS));
    assert_eq!(s.view(ench).move_speed, ms0 + Fixed::from_int(30));
    s.advance(secs(2.1));
    assert!(s.view(ench).hp > hp0 + 200);
}

#[test]
fn edda_rank_five_impetus_deals_twenty_two_and_a_half_percent_of_distance() {
    let kits = vec![
        DraftedKit::from_picks(
            SlotId(0),
            [
                AbilityId::IMPETUS,
                AbilityId::SPLINTER_BLAST,
                AbilityId::COLD_EMBRACE,
            ],
            AbilityId::WINTERS_CURSE,
        ),
        DraftedKit::from_picks(
            SlotId(1),
            [AbilityId::MEAT_HOOK, AbilityId::ROT, AbilityId::FLESH_HEAP],
            AbilityId::DISMEMBER,
        ),
    ];
    let (mut s, [ww, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .at_game_time(605)
        .ability_draft(kits)
        .seats([
            SeatSpec::radiant(HeroId::WINTER_WYVERN)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::IMPETUS, 4),
            SeatSpec::dire(HeroId::PUDGE).at(arena_east(900)),
        ])
        .build();
    let origin = Vec2::from_ints(7200, 7200);
    // Root both heroes BEFORE teleporting so neither steps 1 tick closer before Impetus launches.
    s.hero(ww)
        .root_self(secs(10.0))
        .at(origin)
        .consume_edda(AbilityId::IMPETUS);
    s.hero(foe)
        .root_self(secs(10.0))
        .disarm_self(secs(10.0))
        .at(origin + Vec2::from_ints(400, 0));
    let mark = s.checkpoint();
    s.hero(ww).cast_on(AbilityId::IMPETUS, foe).until_hit();
    assert_eq!(
        s.ability_damage_since(ww, mark, AbilityId::IMPETUS, foe),
        90,
        "ww={:?} foe={:?}",
        s.view(ww).pos,
        s.view(foe).pos
    );
}

#[test]
fn edda_rank_five_natures_attendants_heals_nine_hp_per_wisp_each_pulse() {
    let kits = vec![
        DraftedKit::from_picks(
            SlotId(0),
            [
                AbilityId::NATURES_ATTENDANTS,
                AbilityId::SPLINTER_BLAST,
                AbilityId::COLD_EMBRACE,
            ],
            AbilityId::WINTERS_CURSE,
        ),
        DraftedKit::from_picks(
            SlotId(1),
            [AbilityId::MEAT_HOOK, AbilityId::ROT, AbilityId::FLESH_HEAP],
            AbilityId::DISMEMBER,
        ),
    ];
    let (mut s, [ww, _foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .at_game_time(605)
        .ability_draft(kits)
        .seats([
            SeatSpec::radiant(HeroId::WINTER_WYVERN)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::NATURES_ATTENDANTS, 4),
            SeatSpec::dire(HeroId::PUDGE).at(arena_east(900)),
        ])
        .build();
    s.hero(ww)
        .at(ARENA_WEST)
        .consume_edda(AbilityId::NATURES_ATTENDANTS)
        .set_pools(25, 100);
    let mark = s.checkpoint();
    s.hero(ww).cast(AbilityId::NATURES_ATTENDANTS).until_cast();
    s.advance(secs(0.6));
    let healed: i32 = s
        .events_for(ww)
        .since(mark)
        .all()
        .filter_map(|e| match e.kind {
            EventKind::Healed {
                amount,
                inflictor: Some(Inflictor::Ability(AbilityId::NATURES_ATTENDANTS)),
                ..
            } => Some(amount),
            _ => None,
        })
        .sum();
    assert_eq!(healed, 81);
}

#[test]
fn natures_attendants_rank_two_heals_on_all_eighteen_pulses() {
    let (mut s, [ench, foe]) = TestServer::arena_duel(HeroId::ENCHANTRESS, HeroId::PUDGE);
    s.hero(ench)
        .level(15)
        .skills(&[(AbilityId::NATURES_ATTENDANTS, 2)])
        .set_pools(15, 100);
    s.hero(foe).at(arena_east(900));
    let mark = s.checkpoint();
    s.hero(ench)
        .cast(AbilityId::NATURES_ATTENDANTS)
        .until_cast();
    s.advance(secs(10.5));
    let healed: i32 = s
        .events_for(ench)
        .since(mark)
        .all()
        .filter_map(|e| match e.kind {
            EventKind::Healed {
                amount,
                inflictor: Some(Inflictor::Ability(AbilityId::NATURES_ATTENDANTS)),
                ..
            } => Some(amount),
            _ => None,
        })
        .sum();
    assert_eq!(healed, 18 * 9 * 4);
}

#[test]
fn sproink_moves_exactly_five_hundred_units_and_can_be_interrupted_by_banish() {
    let (mut s, [ench, sd]) = TestServer::arena_duel(HeroId::ENCHANTRESS, HeroId::SHADOW_DEMON);
    s.hero(ench)
        .level(12)
        .skills(&[(AbilityId::IMPETUS, 4), (AbilityId::UNTOUCHABLE, 1)])
        .shard()
        .face_toward(arena_east(500));
    s.hero(sd)
        .level(7)
        .at(arena_east(1200))
        .skills(&[(AbilityId::DISRUPTION, 1)])
        .disarm_self(secs(20.0));

    let start = s.view(ench).pos;
    s.hero(ench).cast(AbilityId::BUNNY_HOP).until_cast();
    s.advance(secs(0.5));
    let end = s.view(ench).pos;
    let dsq = (end - start).length_squared();
    // 500u +/- 8u -> 492^2..=508^2.
    assert!(
        (492 * 492..=508 * 508).contains(&(dsq >> 32)) && end.x < start.x - Fixed::from_int(480),
        "Sproink must hop 500u backward from facing direction (start={start:?}, end={end:?}, dsq={dsq})"
    );

    // Banishing mid-hop via Shadow Demon Disruption interrupts forced movement.
    // Start Disruption (0.3s cast point) 150ms before Sproink (0.4s hop) so Banish lands mid-flight.
    s.hero(ench)
        .at(ARENA_WEST)
        .face_toward(arena_east(500))
        .refresh();
    s.hero(sd).at(arena_east(250)).face_toward(ench);
    s.hero(sd).cast_on(AbilityId::DISRUPTION, ench);
    s.advance(ms(150));
    s.hero(ench).cast(AbilityId::BUNNY_HOP).until_cast();
    s.advance(secs(3.2));
    assert!(
        s.view(ench).pos.x > ARENA_WEST.x - Fixed::from_int(420),
        "Banishing mid-Sproink must halt backward hop before 500u (start={ARENA_WEST:?}, end={:?})",
        s.view(ench).pos
    );
}

#[test]
fn sproink_attacks_without_bonus_damage_when_impetus_is_unlearned_or_absent() {
    for learn_impetus in [0u8, 2u8] {
        let (mut s, [ench, foe]) = TestServer::arena_duel(HeroId::ENCHANTRESS, HeroId::PUDGE);
        s.hero(ench)
            .level(12)
            .skills(&[(AbilityId::UNTOUCHABLE, 1)])
            .shard();
        if learn_impetus > 0 {
            s.hero(ench).learn(AbilityId::IMPETUS, learn_impetus);
        }
        s.hero(foe).at(arena_east(500)).disarm_self(secs(10.0));
        let mark = s.checkpoint();
        s.hero(ench).cast(AbilityId::BUNNY_HOP).until_cast();
        s.advance(secs(1.2));
        assert!(s.attack_damage_since(ench, mark, foe) > 0);
        assert_eq!(
            s.ability_damage_since(ench, mark, AbilityId::IMPETUS, foe) > 0,
            learn_impetus > 0
        );
    }
}

#[test]
fn little_friends_scepter_roots_target_and_frenzies_creeps() {
    let (mut s, [ench, foe]) = TestServer::arena_duel(HeroId::ENCHANTRESS, HeroId::PUDGE);
    s.hero(ench)
        .level(12)
        .skills(&[(AbilityId::ENCHANT, 4), (AbilityId::UNTOUCHABLE, 1)]);
    s.hero(foe).at(arena_east(500)).disarm_self(secs(15.0));
    assert!(
        !s.view(ench)
            .ability_bar()
            .contains(&AbilityId::LITTLE_FRIENDS)
    );

    s.hero(ench).scepter();
    let c1 = s.spawn_demo_neutral_at(ench, NeutralKind::Kobold, arena_offset(450, 50));
    let c2 = s.spawn_demo_melee_creep(ench, Team::Dire, arena_offset(550, -50));

    s.hero(ench)
        .cast_on(AbilityId::LITTLE_FRIENDS, foe)
        .until_effect(foe, EffectId::LITTLE_FRIENDS_ROOT);
    assert!(s.view(foe).is_rooted());
    assert!(s.unit_view(c1).has_effect(EffectId::LITTLE_FRIENDS));
    assert!(s.unit_view(c2).has_effect(EffectId::LITTLE_FRIENDS));
}

#[test]
fn untouchable_pierces_bkb_and_respects_break() {
    let (mut s, [ench, sd]) = TestServer::arena_duel(HeroId::ENCHANTRESS, HeroId::SHADOW_DEMON);
    s.hero(ench)
        .level(18)
        .skills(&[(AbilityId::UNTOUCHABLE, 3)])
        .disarm_self(secs(20.0));
    s.hero(sd)
        .level(6)
        .at(arena_east(140))
        .skills(&[(AbilityId::DEMONIC_PURGE, 1)])
        .scepter()
        .spell_immune(secs(10.0));
    let as_before = s.view(sd).attack_speed;

    s.hero(sd).attack(ench);
    s.wait_for_effect(sd, EffectId::UNTOUCHABLE_SLOW, secs(1.0));
    assert!(s.view(sd).attack_speed < as_before);

    // Break disables Untouchable.
    s.hero(sd).stop();
    s.wait_for_effect_end(sd, EffectId::UNTOUCHABLE_SLOW, secs(5.0));
    s.hero(sd)
        .cast_on(AbilityId::DEMONIC_PURGE, ench)
        .until_cast();
    s.wait_for_status(ench, StatusFlags::BROKEN, secs(2.0));
    s.hero(sd).attack(ench).until_hit();
    assert!(!s.view(sd).has_effect(EffectId::UNTOUCHABLE_SLOW));
}

#[test]
fn enchantress_reset_hero_despawns_converted_units() {
    let (mut s, [ench, foe]) = TestServer::arena_duel(HeroId::ENCHANTRESS, HeroId::PUDGE);
    s.hero(ench)
        .level(12)
        .skills(&[(AbilityId::ENCHANT, 4), (AbilityId::NATURES_ATTENDANTS, 4)]);
    s.hero(foe).at(arena_east(900));
    let creep = s.spawn_demo_melee_creep(ench, Team::Dire, arena_east(200));
    s.hero(ench).cast_on(AbilityId::ENCHANT, creep).until_cast();
    s.hero(ench)
        .cast(AbilityId::NATURES_ATTENDANTS)
        .until_cast();
    assert!(s.try_unit_view(creep).is_some());

    s.hero(ench).reset_hero();
    s.advance(ms(100));
    assert!(s.try_unit_view(creep).is_none());
}

#[test]
fn enchant_transfers_neutral_and_illusion_orders_and_awards_creep_experience() {
    let (mut s, [ench, foe]) = TestServer::arena_duel(HeroId::ENCHANTRESS, HeroId::PUDGE);
    s.hero(ench)
        .level(7)
        .skills(&[(AbilityId::ENCHANT, 4)])
        .scepter();
    s.hero(foe)
        .at(arena_east(600))
        .item(ItemId::MANTA)
        .disarm_self(secs(20.0));

    let neutral = s.spawn_demo_neutral_at(ench, NeutralKind::Kobold, arena_offset(350, 40));
    let xp0 = s.player(ench).xp;
    s.hero(ench)
        .cast_on(AbilityId::ENCHANT, neutral)
        .until_cast();
    assert!(s.player(ench).xp > xp0, "Enchant awards 40% neutral XP");
    assert_eq!(s.unit_view(neutral).team, Team::Radiant);
    // Enchantress can now command the dominated neutral.
    s.unit(neutral)
        .move_to(arena_offset(350, 180))
        .until_arrived();

    // Enchanting an enemy illusion transfers control to Enchantress without applying ENCHANT_SLOW.
    s.hero(foe).use_item(ItemId::MANTA).until_cast();
    s.wait_until(secs(1.0), "Manta illusions spawn", |s| {
        !s.illusions_on_team(foe, Team::Dire).is_empty()
    });
    let illu = s.illusions_on_team(foe, Team::Dire)[0];
    s.hero(ench)
        .refresh()
        .cast_on(AbilityId::ENCHANT, illu)
        .until_cast();
    assert!(s.unit_view(illu).has_effect(EffectId::ENCHANT_DOMINATE));
    assert!(!s.unit_view(illu).has_effect(EffectId::ENCHANT_SLOW));
    assert_eq!(s.unit_view(illu).team, Team::Radiant);
}

#[test]
fn little_friends_is_blocked_once_and_reflected_by_a_hero_without_scepter() {
    let (mut s, [ench, foe]) = TestServer::arena_duel(HeroId::ENCHANTRESS, HeroId::PUDGE);
    s.hero(ench)
        .level(12)
        .skills(&[(AbilityId::ENCHANT, 4), (AbilityId::UNTOUCHABLE, 1)])
        .scepter()
        .item(ItemId::LOTUS_ORB)
        .use_item_on(ItemId::LOTUS_ORB, ench)
        .until_cast();
    s.hero(foe)
        .at(arena_east(400))
        .items(&[ItemId::LOTUS_ORB, ItemId::LINKENS_SPHERE])
        .disarm_self(secs(10.0))
        .use_item_on(ItemId::LOTUS_ORB, foe)
        .until_cast();

    s.hero(ench)
        .cast_on(AbilityId::LITTLE_FRIENDS, foe)
        .until_cast();
    s.advance(ms(500));
    assert!(!s.view(foe).item_ready(ItemId::LINKENS_SPHERE));
    assert!(!s.view(foe).has_effect(EffectId::LITTLE_FRIENDS_ROOT));
    assert!(s.view(ench).has_effect(EffectId::LITTLE_FRIENDS_ROOT));
}

#[test]
fn little_friends_creeps_hit_their_own_hero_and_release_the_order_on_expiry() {
    let (mut s, [ench, foe]) = TestServer::arena_duel(HeroId::ENCHANTRESS, HeroId::PUDGE);
    s.hero(ench)
        .level(12)
        .skills(&[(AbilityId::ENCHANT, 4), (AbilityId::UNTOUCHABLE, 1)])
        .scepter()
        .disarm_self(secs(20.0));
    s.hero(foe).at(arena_east(400)).disarm_self(secs(20.0));
    let creep = s.spawn_demo_melee_creep(ench, Team::Dire, arena_offset(340, 30));

    let mark = s.checkpoint();
    s.hero(ench)
        .cast_on(AbilityId::LITTLE_FRIENDS, foe)
        .until_cast();
    s.advance(secs(1.5));
    assert!(
        s.events_for(ench)
            .since(mark)
            .damaged(foe)
            .by_source(creep.id())
            .any(),
        "Little Friends must force enemy creep to attack its own hero"
    );
    s.advance(secs(6.0));
    assert!(!s.unit_view(creep).has_effect(EffectId::LITTLE_FRIENDS));
}

#[test]
fn rabblerouser_scales_shared_spell_damage_and_excludes_converted_neutrals() {
    // Use ranged foe (Lina, 0 innate melee damage block) so physical neutral hits are clean.
    let (mut s, [ench, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .at_game_time(60)
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::ENCHANTRESS).at(ARENA_WEST),
            SeatSpec::dire(HeroId::LINA).at(arena_east(1200)),
        ])
        .build();
    // Wild Team::Neutral Kobold attacking foe gets L20 Rabble-Rouser (+80%).
    let (neutral, camp_pos) = s.spawn_camp_neutral(ench, NeutralKind::Kobold);
    s.hero(ench)
        .level(20)
        .skills(&[(AbilityId::ENCHANT, 4)])
        .at(camp_pos + Vec2::from_ints(450, 0))
        .disarm_self(secs(30.0));
    s.hero(foe)
        .at(camp_pos + Vec2::from_ints(110, 0))
        .item("item_helm_of_the_dominator");
    let mark1 = s.checkpoint();
    s.hero(foe).attack(neutral).until_hit();
    s.hero(foe).stop().disarm_self(secs(30.0));
    s.wait_until(secs(3.0), "wild neutral hits foe", |s| {
        s.events_for(foe)
            .since(mark1)
            .damaged(foe)
            .by_attack()
            .any()
    });
    let (wild_id, wild_dmg) = s
        .events_for(foe)
        .since(mark1)
        .all()
        .find_map(|e| match e.kind {
            EventKind::Damaged {
                source: Some(src),
                amount,
                inflictor: None,
                ..
            } if amount > 0 => Some((src, amount)),
            _ => None,
        })
        .expect("wild neutral hit");
    let wild_h = s.unit_handle(ench, wild_id);

    // Enchantress's own Enchanted neutral ALSO gets Rabble-Rouser (+80%).
    s.hero(ench)
        .cast_on(AbilityId::ENCHANT, wild_h)
        .until_cast();
    let mark2 = s.checkpoint();
    s.unit(wild_h).attack(foe).until_hit();
    s.unit(wild_h).stop();
    let own_dmg = s
        .events_for(foe)
        .since(mark2)
        .damaged(foe)
        .by_source(wild_id)
        .by_attack()
        .amounts()[0];
    assert!(
        own_dmg >= wild_dmg - 5,
        "own Enchanted neutral keeps Rabble-Rouser (wild={wild_dmg}, own={own_dmg})"
    );

    // Neutral dominated by another hero (foe) attacking Enchantress gets ZERO Rabble-Rouser:
    // its damage is unchanged whether Enchantress is Level 20 unbroken or Broken!
    let (mut s3, [ench3, sd3]) = TestServer::arena_duel(HeroId::ENCHANTRESS, HeroId::SHADOW_DEMON);
    s3.hero(ench3).level(20).disarm_self(secs(25.0));
    s3.hero(sd3)
        .level(6)
        .at(arena_east(350))
        .skills(&[(AbilityId::DEMONIC_PURGE, 1)])
        .scepter()
        .item("item_helm_of_the_dominator")
        .disarm_self(secs(25.0));
    let neutral2 = s3.spawn_demo_neutral_at(ench3, NeutralKind::Kobold, arena_east(120));
    s3.hero(sd3)
        .use_item_on("item_helm_of_the_dominator", neutral2)
        .until_cast();
    s3.wait_until(secs(1.0), "sd dominates neutral2", |s| {
        s.unit_view(neutral2).team == Team::Dire
    });
    let m_a = s3.checkpoint();
    s3.unit(neutral2).attack(ench3).until_hit();
    s3.unit(neutral2).stop();
    let dmg_unbroken = s3
        .events_for(ench3)
        .since(m_a)
        .damaged(ench3)
        .by_attack()
        .amounts()[0];
    s3.hero(sd3)
        .cast_on(AbilityId::DEMONIC_PURGE, ench3)
        .until_cast();
    s3.wait_for_status(ench3, StatusFlags::BROKEN, secs(2.0));
    let m_b = s3.checkpoint();
    s3.unit(neutral2).attack(ench3).until_hit();
    s3.unit(neutral2).stop();
    let dmg_broken = s3
        .events_for(ench3)
        .since(m_b)
        .damaged(ench3)
        .by_attack()
        .amounts()[0];
    assert!(
        (dmg_unbroken - dmg_broken).abs() <= 2,
        "foe-dominated neutral gets 0 Rabble-Rouser amp (unbroken={dmg_unbroken}, broken={dmg_broken})"
    );
}

#[test]
fn enchant_rejects_overlevel_and_immune_creeps_before_spell_block() {
    let (mut s, [ench, foe]) = TestServer::arena_duel(HeroId::ENCHANTRESS, HeroId::PUDGE);
    s.hero(ench).level(7).skills(&[(AbilityId::ENCHANT, 1)]);
    s.hero(foe).at(arena_east(900));
    // Satyr Hellcaller is level 6 (> rank-1 cap 4).
    let satyr = s.spawn_demo_neutral_at(ench, NeutralKind::SatyrHellcaller, arena_east(350));
    let _ = s.hero(ench).try_cast_on(AbilityId::ENCHANT, satyr);
    s.advance(ms(500));
    assert_ne!(s.unit_view(satyr).team, Team::Radiant);

    // At rank 4, Spell Immunity still refuses Enchant before consumption.
    s.hero(ench).skills(&[(AbilityId::ENCHANT, 3)]);
    s.unit(satyr).spell_immune(secs(2.0));
    let _ = s.hero(ench).try_cast_on(AbilityId::ENCHANT, satyr);
    s.advance(ms(500));
    assert_ne!(s.unit_view(satyr).team, Team::Radiant);
    assert!(s.view(ench).ability_ready(AbilityId::ENCHANT));

    // After Spell Immunity ends, Enchant succeeds.
    s.advance(secs(1.8));
    s.hero(ench).cast_on(AbilityId::ENCHANT, satyr).until_cast();
    assert_eq!(s.unit_view(satyr).team, Team::Radiant);
}

#[test]
fn little_friends_keeps_last_seen_position_when_a_victim_enters_fog() {
    let (mut s, [ench, foe]) = ScenarioBuilder::new()
        .no_creeps()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::ENCHANTRESS)
                .at(ARENA_WEST)
                .level(12)
                .learn(AbilityId::ENCHANT, 4)
                .learn(AbilityId::UNTOUCHABLE, 1)
                .scepter(),
            SeatSpec::dire(HeroId::PUDGE).at(arena_east(480)),
        ])
        .build();
    s.hero(ench).at(ARENA_WEST).disarm_self(secs(20.0));
    s.hero(foe).at(arena_east(480)).disarm_self(secs(20.0));
    let creep = s.spawn_demo_melee_creep(ench, Team::Radiant, arena_east(200));

    s.hero(ench)
        .cast_on(AbilityId::LITTLE_FRIENDS, foe)
        .until_effect(foe, EffectId::LITTLE_FRIENDS_ROOT);
    assert!(s.unit_view(creep).has_effect(EffectId::LITTLE_FRIENDS));

    // Victim moves far into fog: creep marches toward last-seen position and never tracks into fog.
    s.hero(foe).at(arena_east(3200));
    let mark = s.checkpoint();
    s.advance(secs(1.0));
    assert!(!s.events_for(foe).since(mark).damaged(foe).any());
    assert!(s.unit_view(creep).pos.x < arena_east(1000).x);
}

#[test]
fn enchant_slows_enemy_creep_heroes_and_refreshes_allied_enchanted_creep() {
    let (mut s, [ench, ld]) = TestServer::arena_duel(HeroId::ENCHANTRESS, HeroId::LONE_DRUID);
    s.hero(ench)
        .level(7)
        .skills(&[(AbilityId::ENCHANT, 4)])
        .disarm_self(secs(20.0));
    s.hero(ld)
        .at(arena_east(400))
        .disarm_self(secs(20.0))
        .cast(AbilityId::SPIRIT_BEAR)
        .until_cast();
    let bear = s.require_unit(ench, |u| {
        u.team == Team::Dire && u.kind == UnitKind::CreepHero
    });
    s.hero(ld)
        .control(bear, bota_proto::ControlKind::Disarm, secs(20.0));

    // Enchanting enemy creep-hero (Spirit Bear) slows it without dominating it.
    s.hero(ench).cast_on(AbilityId::ENCHANT, bear).until_cast();
    assert_eq!(s.unit_view(bear).team, Team::Dire);
    assert!(s.unit_view(bear).has_effect(EffectId::ENCHANT_SLOW));

    // Re-enchanting own enchanted neutral refreshes duration without double XP.
    let neutral = s.spawn_demo_neutral_at(ench, NeutralKind::SatyrSoulstealer, arena_east(200));
    s.unit(neutral).disarm_self(secs(20.0));
    s.hero(ench)
        .refresh()
        .cast_on(AbilityId::ENCHANT, neutral)
        .until_cast();
    assert_eq!(s.unit_view(neutral).team, Team::Radiant);
    let xp1 = s.player(ench).xp;
    s.advance(secs(2.0));
    s.hero(ench)
        .refresh()
        .cast_on(AbilityId::ENCHANT, neutral)
        .until_cast();
    assert_eq!(s.player(ench).xp, xp1);
}

#[test]
fn dominate_and_persuade_reject_creep_heroes_and_enforce_full_hotd_overlord_contract() {
    let (mut s, [ench, ld, foe]) =
        TestServer::arena_vs_two(HeroId::ENCHANTRESS, HeroId::LONE_DRUID, HeroId::PUDGE);
    s.hero(ench)
        .item(ItemId::HELM_OF_THE_DOMINATOR)
        .item(ItemId::HELM_OF_THE_OVERLORD)
        .disarm_self(secs(20.0));
    s.hero(ld)
        .at(arena_east(400))
        .disarm_self(secs(20.0))
        .cast(AbilityId::SPIRIT_BEAR)
        .until_cast();
    s.hero(foe).at(arena_east(1200));

    let bear = s.require_unit(ench, |u| {
        u.team == Team::Dire && u.kind == UnitKind::CreepHero
    });
    let siege = s.spawn_demo_lane_creep(
        ench,
        Team::Dire,
        bota_proto::UnitKind::CreepSiege,
        bota_proto::CreepTier::Normal,
        arena_east(260),
    );
    // Helm of the Overlord refuses creep-hero and siege creep.
    let _ = s
        .hero(ench)
        .try_use_item_on(ItemId::HELM_OF_THE_OVERLORD, bear);
    let _ = s
        .hero(ench)
        .try_use_item_on(ItemId::HELM_OF_THE_OVERLORD, siege);
    s.advance(ms(200));
    assert_eq!(s.unit_view(bear).team, Team::Dire);
    assert_eq!(s.unit_view(siege).team, Team::Dire);

    // HotD dominating lane creep awards half gold & XP, locks on player damage, kills on drop.
    let creep = s.spawn_demo_melee_creep(ench, Team::Dire, arena_east(200));
    s.unit(creep).stop().disarm_self(secs(20.0));
    let gold0 = s.player(ench).gold();
    let xp0 = s.player(ench).xp;
    s.hero(ench)
        .use_item_on(ItemId::HELM_OF_THE_DOMINATOR, creep)
        .until_cast();
    s.wait_until(secs(1.0), "HotD dominates lane creep", |s| {
        s.unit_view(creep).team == Team::Radiant
    });
    assert!(s.player(ench).gold() > gold0 && s.player(ench).xp > xp0);

    // Enemy hero damaging dominated creep puts HotD on 3s damage lock, not Overlord.
    s.hero(ench).refresh();
    s.hero(foe).at(arena_east(280)).attack(creep).until_hit();
    s.hero(foe).stop();
    s.advance(ms(50));
    assert!(!s.view(ench).item_ready(ItemId::HELM_OF_THE_DOMINATOR));
    assert!(s.view(ench).item_ready(ItemId::HELM_OF_THE_OVERLORD));

    // Dropping HotD kills the dominated lane creep.
    s.hero(ench)
        .drop_item(ItemId::HELM_OF_THE_DOMINATOR, ARENA_WEST);
    s.advance(ms(100));
    assert!(s.try_unit_view(creep).is_none());
    let _ = Vec2::ZERO;
}

#[test]
fn enchantress_rabblerouser_amplifies_enchanted_neutral_creep_damage() {
    use bota_core::NeutralKind;
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::SlotId;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::TestServer;
    use bota_testkit::east;
    use bota_testkit::offset;
    use bota_testkit::secs;

    let hit_at_level = |lvl: u8| -> i32 {
        let (mut s, [ench, axe]) =
            TestServer::arena_duel_at(HeroId::ENCHANTRESS, HeroId::AXE, 1500);
        s.hero(ench).level(lvl).learn(AbilityId::ENCHANT, 1);
        let pos = east(ARENA_WEST, 180);
        let wildkin = s.spawn_demo_neutral_at(ench, NeutralKind::Wildkin, pos);
        s.unit(wildkin).hold();
        s.hero(ench).cast_on(AbilityId::ENCHANT, wildkin);
        s.wait_until(secs(1.0), "Wildkin Enchanted", |s| {
            s.unit_view(wildkin).owner == Some(SlotId(ench.index() as u8))
        });
        s.hero(ench).at(east(ARENA_WEST, -1500));
        s.unit(wildkin).move_to(offset(pos, 0, 900)).until_arrived();
        let iso = s.unit_view(wildkin).pos;
        s.hero(axe).at(east(iso, 110));
        let hp0 = s.view(axe).hp;
        s.unit(wildkin).attack(axe).until_hit();
        hp0 - s.view(axe).hp
    };
    let d1 = hit_at_level(1);
    let d25 = hit_at_level(25);
    assert!(
        d25 >= d1 * 130 / 100 && d25 <= d1 * 205 / 100 && d25 > d1 + 10,
        "d1={d1}, d25={d25}"
    );
}

#[test]
fn enchantress_enchant_talents_do_not_buff_hero_at_enchant_level_zero() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::TalentSlot;
    use bota_testkit::TestServer;
    use bota_testkit::ms;

    let (mut s, [ench, _axe]) = TestServer::arena_duel_at(HeroId::ENCHANTRESS, HeroId::AXE, 400);
    s.hero(ench).level(10);
    assert_eq!(s.view(ench).ability_level(AbilityId::ENCHANT), Some(0));
    let armor0 = s.view(ench).armor;
    s.hero(ench).talent(TalentSlot(1));
    s.advance(ms(170));
    assert_eq!(s.view(ench).armor, armor0);
}
