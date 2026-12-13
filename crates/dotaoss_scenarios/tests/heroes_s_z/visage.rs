//! Protocol-only causal E2E tests for Visage (`npc_dota_hero_visage`).

use crate::common::*;
use dotaoss_proto::{RulePreset, SlotId};

fn me() -> Seat {
    Seat::rad(Hero::VISAGE)
}

#[test]
fn visage_l1_stats_and_grave_chill_steals_speed_and_linkens() {
    let (mut s, [v, foe]) = duel(me(), pudge_at(400));
    assert_eq!(s.view(v).move_speed, Fixed::from_int(285));
    assert_eq!(s.view(v).attack_range, Fixed::from_int(600));

    s.hero(v)
        .level(15)
        .skills(&[(Ab::GRAVE_CHILL, 4), (Ab::SUMMON_FAMILIARS, 1)])
        .cast(Ab::SUMMON_FAMILIARS)
        .until_cast();
    let fams = s.wait_summons(v, Ab::SUMMON_FAMILIARS, 2);
    assert_eq!(fams.len(), 2);

    let (foe_ms0, hero_ms0) = (s.view(foe).move_speed, s.view(v).move_speed);
    s.hero(v).cast_on(Ab::GRAVE_CHILL, foe).until_cast();
    s.expect_effect(foe, Ef::GRAVE_CHILL_DEBUFF);
    s.expect_effect(v, Ef::GRAVE_CHILL_BUFF);
    s.expect_effect(fams[0], Ef::GRAVE_CHILL_BUFF);
    assert_eq!(
        s.view(foe).move_speed - foe_ms0,
        Fixed::from_int(-(280 * 30 / 100))
    );
    assert_eq!(
        s.view(v).move_speed - hero_ms0,
        Fixed::from_ratio(285 * 30, 100)
    );

    // Linken's Sphere blocks Grave Chill.
    s.dispel(foe, false, false);
    s.hero(foe).item(Item::LINKENS_SPHERE);
    s.hero(v)
        .refresh_hero(true, true)
        .cast_on(Ab::GRAVE_CHILL, foe)
        .until_cast();
    s.expect_no_effect(foe, Ef::GRAVE_CHILL_DEBUFF);
}

#[test]
fn soul_assumption_accumulates_charges_and_applies_talents() {
    let (mut s, [v, foe]) = duel(
        me().level(20)
            .learn(Ab::SOUL_ASSUMPTION, 4)
            .talent(TalentSlot(1)) // L10R -1s CD (4 -> 3s)
            .talent(TalentSlot(2)) // L15L target_count = 3
            .talent(TalentSlot(5)) // L20R +30 dmg/charge
            .item("item_dagon_2"),
        pudge_at(500),
    );
    let foe_pos = s.view(foe).pos;
    let extra1 = s.spawn_demo_melee_creep(v, Team::Dire, east(foe_pos, 120));
    let extra2 = s.spawn_demo_melee_creep(v, Team::Dire, east(foe_pos, -120));

    // Dagon 2 deals 500 * 0.73 = 365 post-MR -> exact 3 Soul Assumption charges.
    s.hero(v)
        .use_item_on("item_dagon_2", foe)
        .until_damage_on(foe);
    let log = s.measure(v, |s| {
        s.hero(v).cast_on(Ab::SOUL_ASSUMPTION, foe).until_cast();
        assert_eq!(
            s.view(v).ability_cooldown_remaining(Ab::SOUL_ASSUMPTION),
            3.0.s()
        );
        s.wait_for_no_projectiles(v, 2.s());
    });
    let raw = 20 + 3 * (70 + 30);
    assert_eq!(log.damaged(foe).by(Ab::SOUL_ASSUMPTION).amounts(), [234]);
    assert_eq!(log.damaged(extra1).by(Ab::SOUL_ASSUMPTION).amounts(), [raw]);
    assert_eq!(log.damaged(extra2).by(Ab::SOUL_ASSUMPTION).amounts(), [raw]);
}

#[test]
fn soul_assumption_hits_bkb_without_recharging_itself() {
    let (mut s, [v, foe]) = duel(me().level(7).learn(Ab::SOUL_ASSUMPTION, 4), pudge_at(500));
    s.activate_bkb(foe);
    s.hero(foe)
        .item("item_dagon_2")
        .use_item_on("item_dagon_2", v)
        .until_damage_on(v);
    let foe_p = s.view(foe).pos;
    s.hero(foe).drop_item("item_dagon_2", foe_p);

    let first = s
        .measure(v, |s| {
            s.hero(v)
                .cast_on(Ab::SOUL_ASSUMPTION, foe)
                .until_damage_on(foe);
        })
        .damaged(foe)
        .by(Ab::SOUL_ASSUMPTION)
        .amounts();
    assert_eq!(first, [68]);

    // Immediate re-cast has 0 charges -> deals base 20 mitigated (<= 10), not charged.
    let second = s
        .measure(v, |s| {
            s.hero(v)
                .refresh_hero(true, true)
                .cast_on(Ab::SOUL_ASSUMPTION, foe)
                .until_damage_on(foe);
        })
        .damaged(foe)
        .by(Ab::SOUL_ASSUMPTION)
        .total();
    assert!(second <= 10, "bolt recharged itself: {second}");
}

#[test]
fn soul_assumption_ignores_self_and_lane_creep_damage() {
    let (mut s, [v, foe]) = duel(me().level(7).learn(Ab::SOUL_ASSUMPTION, 4), pudge_at(500));
    let creep = s.spawn_demo_melee_creep(v, Team::Dire, arena_east(120));
    s.hero(foe).damage(120, Dk::Pure);
    s.unit(creep).damage_on(v, 120, Dk::Pure);
    let dmg = s
        .measure(v, |s| {
            s.hero(v)
                .cast_on(Ab::SOUL_ASSUMPTION, foe)
                .until_damage_on(foe);
        })
        .damaged(foe)
        .by(Ab::SOUL_ASSUMPTION)
        .total();
    assert!(dmg <= 20, "dmg={dmg}");
}

#[test]
fn soul_assumption_gains_charges_from_roshan_damage() {
    let (mut s, [v, foe]) = arena_facing([
        me().level(7).learn(Ab::SOUL_ASSUMPTION, 4),
        pudge_at(500).passive(),
    ]);
    let (roshan, rosh_pos) = s.find_roshan_in_pit(v);
    s.hero(v).at(east(rosh_pos, 120));
    s.hero(foe).at(east(rosh_pos, 350));
    let m_hits = s.checkpoint();
    s.hero(v).attack(roshan).until_hit().hold();
    s.wait_until(6.s(), "Roshan damages Visage >= 110", |s| {
        s.events_for(v).since(m_hits).damaged(v).total() >= 110
    });
    let dmg = s
        .measure(v, |s| {
            s.hero(v)
                .cast_on(Ab::SOUL_ASSUMPTION, foe)
                .until_damage_on(foe);
        })
        .damaged(foe)
        .by(Ab::SOUL_ASSUMPTION)
        .total();
    assert!(dmg > 50, "Roshan charge dmg={dmg}");
}

#[test]
fn gravekeepers_cloak_layers_aura_break_and_recovery_talent() {
    let (mut s, [v, foe]) = duel(
        me().level(25)
            .skills(&[(Ab::GRAVEKEEPERS_CLOAK, 4), (Ab::SUMMON_FAMILIARS, 1)])
            .talent(TalentSlot(7)), // L25R -2s recovery (4s -> 2s)
        pudge_at(400),
    );
    s.hero(v).cast(Ab::SUMMON_FAMILIARS).until_cast();
    let fam = s.wait_summons(v, Ab::SUMMON_FAMILIARS, 2)[0];
    s.expect_effect(v, Ef::GRAVEKEEPERS_CLOAK);
    s.expect_effect(fam, Ef::GRAVEKEEPERS_CLOAK_AURA);

    // 4 layers (80% DR): Dagon 5 (800 magical × 20% × unresisted share) sheds 1 layer -> 3 layers.
    let d1 = s
        .measure(v, |s| s.hit_with_dagon(foe, v))
        .damaged(v)
        .total();
    assert_eq!(
        d1,
        (160 * (10000 - s.view(v).magic_resist_bp()) + 9999) / 10000
    );

    let probe = |s: &mut TestServer, dmg: u16| {
        total_dmg(s, v, v, |s| {
            s.hero(foe).damage_on(v, dmg, Dk::Pure);
        })
    };
    // 3 layers (60% DR): 50 Pure -> 20.
    assert_eq!(probe(&mut s, 50), 20);
    // L25R recovers lost layer in 2s -> 4 layers (80% DR): 50 Pure -> 10.
    s.advance(2.3.s());
    assert_eq!(probe(&mut s, 50), 10);
    // Dota 7.42a build 6997: Break disables Gravekeeper's Cloak damage reduction (200 Pure -> 200).
    s.break_passives(v, 3.s());
    assert_eq!(probe(&mut s, 200), 200);
}

#[test]
fn summon_familiars_recast_stone_form_independent_cd_recall_last_hit_and_talents() {
    let (mut s, [v, foe]) = arena_facing([
        me().level(25)
            .learn(Ab::SUMMON_FAMILIARS, 3)
            .talent(TalentSlot(4)) // L20L -1 armor/hit
            .talent(TalentSlot(6)), // L25L +1 Familiar (3 total)
        pudge_at(150),
    ]);
    let dmg0 = s.view(v).attack_damage_min;

    s.hero(v).cast(Ab::SUMMON_FAMILIARS).until_cast();
    assert_eq!(
        s.view(v).ability_cooldown_remaining(Ab::SUMMON_FAMILIARS),
        100.0.s()
    );
    let fams1 = s.wait_summons(v, Ab::SUMMON_FAMILIARS, 3);
    assert_eq!(fams1.len(), 3);
    let fam_dmg0 = s.unit_view(fams1[0]).attack_damage_min;
    s.hero(v).talent(TalentSlot(0)); // L10L +6 damage to Visage and Familiars
    assert_eq!(s.view(v).attack_damage_min, dmg0 + 6);
    assert_eq!(s.unit_view(fams1[0]).attack_damage_min, fam_dmg0 + 6);

    // Recast replaces old Familiars without exceeding cap.
    s.hero(v)
        .refresh_hero(true, true)
        .cast(Ab::SUMMON_FAMILIARS)
        .until_cast();
    let fams2 = s.wait_summons(v, Ab::SUMMON_FAMILIARS, 3);
    assert_eq!(fams2.len(), 3);
    assert!(s.try_unit_view(fams1[0]).is_none());

    // L20L: Single Familiar attack applies -1 armor stack.
    s.disarm_all(&[v, foe], 60.s());
    s.hero(v).hold();
    for &f in &fams2 {
        s.unit(f).at(arena_east(-500)).hold();
    }
    s.wait_for_effect_end(foe, Ef::VISAGE_ARMOR_REDUCTION, 8.s());
    let foe_p = s.view(foe).pos;
    s.unit(fams2[0]).at(east(foe_p, -120));
    let armor0 = s.view(foe).armor;
    s.unit(fams2[0]).attack(foe).until_hit();
    s.unit(fams2[0]).at(arena_east(-500)).hold();
    s.expect_effect(foe, Ef::VISAGE_ARMOR_REDUCTION);
    assert_eq!(armor0 - s.view(foe).armor, Fixed::ONE);

    // Familiar last hit credits Visage gold and last_hits.
    let creep = s.spawn_demo_melee_creep(v, Team::Dire, east(s.unit_view(fams2[0]).pos, 120));
    s.deal_damage_unit(v, creep, 520, Dk::Pure);
    let (gold0, cs0) = (
        s.player(v).gold(),
        s.player(v).creep_score.map_or(0, |c| c.last_hits),
    );
    s.unit(fams2[0]).attack(creep);
    s.wait_for_unit_gone(creep, 3.s());
    assert!(s.player(v).gold() > gold0);
    assert_eq!(s.player(v).creep_score.map_or(0, |c| c.last_hits), cs0 + 1);

    // Independent Stone Form cooldowns and Recall preserving Summon Familiars cooldown.
    let far = arena_east(600);
    s.unit(fams2[0]).at(far);
    s.hero(v)
        .toggle_auto(Ab::STONE_FORM_SELF_CAST)
        .cast_on(Ab::STONE_FORM_SELF_CAST, far)
        .until_effect(fams2[0], Ef::FAMILIAR_STONE_FORM);
    let foe_p2 = s.view(foe).pos;
    s.unit(fams2[1]).at(foe_p2);
    let sf_dmg = s
        .measure(v, |s| {
            s.hero(v)
                .cast(Ab::STONE_FORM_SELF_CAST)
                .until_effect(foe, Ef::STUNNED);
        })
        .damaged(foe)
        .total();
    assert!(sf_dmg > 0);

    // Alt-cast Summon Familiars -> Recall (10s CD) preserves Summon Familiars cooldown.
    s.advance(6.5.s());
    let cd_before = s.view(v).ability_cooldown_remaining(Ab::SUMMON_FAMILIARS);
    s.hero(v)
        .toggle_auto(Ab::SUMMON_FAMILIARS)
        .cast(Ab::SUMMON_FAMILIARS)
        .until_cast();
    assert!(s.view(v).ability_cooldown_remaining(Ab::SUMMON_FAMILIARS) <= 10.5.s());
    s.hero(v).toggle_auto(Ab::SUMMON_FAMILIARS);
    let cd_after = s.view(v).ability_cooldown_remaining(Ab::SUMMON_FAMILIARS);
    assert!(cd_after <= cd_before && cd_after > 50.s());
    s.wait_until(4.5.s(), "Recalled Familiar arrives", |s| {
        s.unit_view(fams2[0])
            .pos
            .within(s.view(v).pos, Fixed::from_int(120))
    });
}

#[test]
fn stone_form_shard_cloak_cast_silent_as_the_grave_and_reset_teardown() {
    let (mut s, [v, foe]) = arena_facing([
        me().level(18)
            .skills(&[(Ab::GRAVEKEEPERS_CLOAK, 4), (Ab::SUMMON_FAMILIARS, 3)]),
        pudge_at(550).passive(),
    ]);
    assert!(s.view(v).ability(Ab::GRAVEKEEPERS_CLOAK).passive);

    // Innate Silent as the Grave: L18 CD = 36.5s; ends on attack launch BEFORE hit.
    s.hero(v).cast(Ab::SUMMON_FAMILIARS).until_cast();
    let fams = s.wait_summons(v, Ab::SUMMON_FAMILIARS, 2);
    for &fam in &fams {
        s.unit(fam).stop();
    }
    s.hero(v).cast(Ab::SILENT_AS_THE_GRAVE).until_cast();
    let satg_cd = s
        .view(v)
        .ability_cooldown_remaining(Ab::SILENT_AS_THE_GRAVE);
    assert!(satg_cd >= 36.s() && satg_cd <= 36.6.s(), "cd={satg_cd:?}");
    s.expect_effect(v, Ef::SILENT_AS_THE_GRAVE);
    assert!(!s.view(v).is_invisible());

    let foe_hp0 = s.view(foe).hp;
    s.hero(v).attack(foe);
    s.wait_for_effect_end(v, Ef::SILENT_AS_THE_GRAVE, 1.5.s());
    assert_eq!(s.view(foe).hp, foe_hp0);
    s.expect_effect(v, Ef::SILENT_AS_THE_GRAVE_BONUS);
    for &fam in &fams {
        s.expect_effect(fam, Ef::SILENT_AS_THE_GRAVE);
        s.expect_effect(fam, Ef::SILENT_AS_THE_GRAVE_BONUS);
    }
    s.hero(v).stop();

    // Scepter upgrades Silent as the Grave with Invisibility.
    s.hero(v)
        .scepter()
        .refresh_hero(true, true)
        .cast(Ab::SILENT_AS_THE_GRAVE)
        .until_cast();
    assert!(s.view(v).is_invisible());

    // Shard activates Gravekeeper's Cloak directly as Stone Form (125 mana, 65s CD, invuln, 41 dmg through BKB).
    s.hero(v).shard().at(ARENA_WEST).refresh_hero(true, true);
    s.hero(foe).at(arena_east(150));
    let cloak_ab = s.view(v).ability(Ab::GRAVEKEEPERS_CLOAK);
    assert!(!cloak_ab.passive && cloak_ab.mana_cost == Some(125));
    assert_eq!(s.view(v).ability_level(Ab::STONE_FORM_SELF_CAST), Some(3));

    s.activate_bkb(foe);
    let sf_hits = s
        .measure(v, |s| {
            s.hero(v).cast(Ab::GRAVEKEEPERS_CLOAK).until_cast();
            assert_eq!(
                s.view(v).ability_cooldown_remaining(Ab::GRAVEKEEPERS_CLOAK),
                65.0.s()
            );
            s.wait_effect(v, Ef::VISAGE_STONE_FORM);
            assert!(s.view(v).is_invulnerable() && !s.view(foe).is_stunned());
        })
        .damaged(foe)
        .by(Ab::CLOAK_STONE_FORM)
        .amounts();
    assert_eq!(sf_hits, [41]);

    // ResetHero despawns all Familiars cleanly.
    s.hero(v).reset_hero();
    assert!(
        s.find_units(v, |u| u.summoned_by
            == Some(Inflictor::Ability(Ab::SUMMON_FAMILIARS)))
            .is_empty()
    );
}

#[test]
fn visage_scepter_silent_as_the_grave_invisibility_is_independent_for_familiars() {
    let (mut s, [visage, axe]) = arena_of([me().level(18).max_abilities().scepter(), axe_at(1600)]);
    s.hero(visage).cast(Ab::SUMMON_FAMILIARS).until_cast();
    s.wait_summons(visage, Ab::SUMMON_FAMILIARS, 2);
    s.hero(visage).cast(Ab::SILENT_AS_THE_GRAVE).until_cast();
    s.wait_for_status(visage, Sf::INVISIBLE, 1.5.s());
    let fam = s.wait_spawn(visage, "invisible familiar", |u| {
        u.owner == Some(SlotId(0))
            && u.effects.iter().any(|e| e.id == Ef::SILENT_AS_THE_GRAVE)
            && u.kind != UnitKind::Hero
    });
    s.expect_status(fam, Sf::INVISIBLE);
    s.hero(axe).at(arena_east(520)).stop();
    s.unit(fam).attack(axe);
    s.wait_for_status_end(fam, Sf::INVISIBLE, 3.s());
    s.expect_status(visage, Sf::INVISIBLE);
}

#[test]
fn visage_soul_assumption_counts_damage_to_illusions() {
    let (mut s, [vis, sven]) = arena_of([
        me().level(7)
            .learn(Ab::SOUL_ASSUMPTION, 4)
            .item("item_shivas_guard"),
        dire(Hero::SVEN, 750).level(10).item(Item::MANTA),
    ]);
    s.hero(vis).stop();
    s.hero(sven).stop();
    let illus = s.spawn_manta_illusions(sven);
    s.hero(sven).at(arena_east(3500)).stop();
    s.hero(vis).at(arena_east(750)).stop();
    let vis_illus: Vec<_> = s
        .view_of(vis)
        .units()
        .filter(|u| {
            u.team == Team::Dire
                && u.hero == Some(Hero::SVEN)
                && u.pos.within(arena_east(750), Fixed::from_int(400))
        })
        .map(|u| u.id)
        .collect();
    assert!(!vis_illus.is_empty() && !illus.is_empty());
    for &ill in &vis_illus {
        s.hero(vis).stun(ill, 6.s());
    }
    let shiva_dmg = s
        .measure(vis, |s| {
            s.hero(vis).use_item("item_shivas_guard").until_cast();
            s.advance(1.2.s());
        })
        .damaged_unit(vis_illus[0])
        .total();
    assert!(shiva_dmg >= 200, "shiva_dmg={shiva_dmg}");

    s.hero(sven)
        .at(arena_east(1500))
        .root_self(10.s())
        .disarm_self(10.s());
    let sven_pos = s.view(sven).pos;
    let sven_for_vis = s
        .view_of(vis)
        .units()
        .filter(|u| u.team == Team::Dire && u.hero == Some(Hero::SVEN))
        .min_by_key(|u| (u.pos - sven_pos).length_squared())
        .expect("Sven visible")
        .id;
    let m_soul = s.checkpoint();
    s.hero(vis)
        .cast_on(Ab::SOUL_ASSUMPTION, sven_for_vis)
        .until_cast();
    s.wait_until(2.s(), "Soul Assumption hits Sven", |s| {
        s.events_for(sven)
            .since(m_soul)
            .damaged(sven)
            .by(Ab::SOUL_ASSUMPTION)
            .total()
            > 0
    });
    let soul_dmg = s
        .events_for(sven)
        .since(m_soul)
        .damaged(sven)
        .by(Ab::SOUL_ASSUMPTION)
        .total();
    assert!(soul_dmg > 0 && soul_dmg <= 20, "0 charges dmg={soul_dmg}");
}

#[test]
fn visage_silent_as_the_grave_fails_to_buff_familiar_damage() {
    let (mut s, [vis, sven]) = arena_of([
        me().level(6)
            .scepter()
            .skills(&[(Ab::GRAVE_CHILL, 1), (Ab::SUMMON_FAMILIARS, 1)]),
        sven_at(550).passive(),
    ]);
    s.hero(vis).cast(Ab::SUMMON_FAMILIARS).until_cast();
    s.wait_summons(vis, Ab::SUMMON_FAMILIARS, 2);
    let fam = s.controlled_with_ability(vis, Ab::SUMMON_FAMILIARS_STONE_FORM);
    let dmg0 = s.unit_view(fam).attack_damage;
    s.hero(vis)
        .cast(Ab::SILENT_AS_THE_GRAVE)
        .until_effect(vis, Ef::SILENT_AS_THE_GRAVE)
        .cast_on(Ab::GRAVE_CHILL, sven)
        .until_effect(vis, Ef::SILENT_AS_THE_GRAVE_BONUS);
    assert!(s.unit_view(fam).attack_damage > dmg0);
    s.expect_effect(fam, Ef::SILENT_AS_THE_GRAVE_BONUS);
}

#[test]
fn visage_break_strips_familiar_natural_flight_and_cloak_reduction() {
    let (mut s, [vis, sd]) = arena_of([
        me().level(6)
            .skills(&[(Ab::GRAVEKEEPERS_CLOAK, 4), (Ab::SUMMON_FAMILIARS, 1)]),
        dire(Hero::SHADOW_DEMON, 450)
            .level(6)
            .scepter()
            .learn(Ab::DEMONIC_PURGE, 1)
            .passive(),
    ]);
    s.hero(vis).cast(Ab::SUMMON_FAMILIARS).until_cast();
    s.wait_summons(vis, Ab::SUMMON_FAMILIARS, 2);
    let fam = s.controlled_with_ability(vis, Ab::SUMMON_FAMILIARS_STONE_FORM);
    s.expect_status(fam, Sf::FLYING_MOVEMENT);
    s.expect_status(fam, Sf::FLYING_VISION);
    s.hero(sd).cast_on(Ab::DEMONIC_PURGE, vis).until_cast();
    s.wait_for_status(vis, Sf::BROKEN, 1.5.s());
    s.expect_status(fam, Sf::FLYING_MOVEMENT);
    s.expect_status(fam, Sf::FLYING_VISION);
    s.expect_effect(fam, Ef::GRAVEKEEPERS_CLOAK_AURA);
}

/// H3-258 (M7): Break on Visage disables gaining new Gravekeeper's Cloak layers, NOT DR of existing layers.
#[test]
fn visage_break_preserves_damage_reduction_of_existing_cloak_layers() {
    const RIVER: Vec2 = Vec2::from_ints(8700, 8800);
    let (mut s, [visage, sd]) = TestServer::arena([
        me().at(RIVER).level(19).max_abilities(),
        Seat::dire(Hero::SHADOW_DEMON)
            .at(east(RIVER, 500))
            .level(19)
            .max_abilities()
            .scepter(),
    ])
    .preset(RulePreset::SoloMid)
    .seed(26)
    .passive()
    .build();

    // Wait for all 4 Cloak layers to stack, then Break with Scepter Demonic Purge.
    s.advance(4.s());
    s.hero(sd).cast_on(Ab::DEMONIC_PURGE, visage).until_cast();
    assert!(
        s.view(visage)
            .has_effect_from(Inflictor::Ability(Ab::DEMONIC_PURGE))
    );
    let hp0 = s.view(visage).hp;
    s.deal_damage(visage, visage, 200, Dk::Pure);
    // Dota 7.42a build 6997: Break disables Gravekeeper's Cloak damage reduction -> 200 Pure deals 200.
    assert_eq!(hp0 - s.view(visage).hp, 200);
}

#[test]
fn visage_familiar_is_ancient_for_frostbite_and_rejects_creep_spells() {
    let (mut s, [vis, cm, doom]) = TestServer::arena([
        Seat::rad(Hero::VISAGE)
            .level(6)
            .learn(Ab::SUMMON_FAMILIARS, 1)
            .passive(),
        Seat::dire(Hero::CRYSTAL_MAIDEN)
            .east(300)
            .learn(Ab::FROSTBITE, 1)
            .passive(),
        Seat::dire(Hero::DOOM_BRINGER)
            .east(450)
            .level(7)
            .learn(Ab::DEVOUR, 4)
            .item("item_hand_of_midas")
            .item("item_helm_of_the_dominator")
            .passive(),
    ])
    .build();
    s.hero(vis).cast(Ab::SUMMON_FAMILIARS).until_cast();
    let fam = s.summoned(vis, Ab::SUMMON_FAMILIARS, "npc_dota_visage_familiar1", 0);
    s.unit(fam).at(arena_east(120)).hold();

    // Ancient flag gives hero Frostbite tick damage (6 ticks × 25 magical through 35% MR:
    // 6 × floor(16.25) = 96 to 6 × ceil(16.25) = 102), rather than non-ancient creep 4x (390).
    let mark = s.checkpoint();
    s.hero(cm).cast_on(Ab::FROSTBITE, fam).until_cast();
    s.advance(2.s());
    s.observe(fam).alive.assert_true();
    s.observe_damage_since(mark, fam)
        .by(Ab::FROSTBITE)
        .assert_in(dotaoss_testkit::Interval::data(
            "L1 Frostbite 6 hero ticks × 25 magical through 35% familiar MR (96..=102)",
            94..=103,
        ));

    // Hand of Midas, Helm of the Dominator, and unsharded Doom Devour all reject Visage Familiars.
    s.hero(doom).use_item_on("item_hand_of_midas", fam);
    s.hero(doom).use_item_on("item_helm_of_the_dominator", fam);
    s.hero(doom).cast_on(Ab::DEVOUR, fam);
    s.advance(400.ms());
    s.observe(fam).alive.assert_true();
    s.observe(doom)
        .item("item_hand_of_midas")
        .cooldown
        .assert_eq(std::time::Duration::ZERO);
    s.observe(doom)
        .item("item_helm_of_the_dominator")
        .cooldown
        .assert_eq(std::time::Duration::ZERO);
    s.observe(doom)
        .ability(Ab::DEVOUR)
        .cooldown
        .assert_eq(std::time::Duration::ZERO);
}
