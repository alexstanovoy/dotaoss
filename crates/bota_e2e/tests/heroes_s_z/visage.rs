//! Protocol-only causal E2E tests for Visage (`npc_dota_hero_visage`).

use bota_proto::{
    AbilityId, DamageKind, EffectId, Fixed, HeroId, Inflictor, ItemId, TalentSlot, Team, Vec2,
};
use bota_testkit::{ARENA_WEST, TestServer, secs};

#[test]
fn visage_l1_stats_and_grave_chill_steals_speed_and_linkens() {
    let (mut s, [v, foe]) = TestServer::arena_duel_facing(HeroId::VISAGE, HeroId::PUDGE, 400);
    assert_eq!(s.view(v).move_speed, Fixed::from_int(285));
    assert_eq!(s.view(v).attack_range, Fixed::from_int(600));

    s.hero(v)
        .level(15)
        .learn(AbilityId::GRAVE_CHILL, 4)
        .learn(AbilityId::SUMMON_FAMILIARS, 1);
    s.hero(v)
        .cast(AbilityId::SUMMON_FAMILIARS)
        .until_cast_within(secs(1.0));
    let fams = s.controlled_units(v, |u| {
        u.summoned_by == Some(Inflictor::Ability(AbilityId::SUMMON_FAMILIARS))
    });
    assert_eq!(fams.len(), 2);

    let foe_ms0 = s.view(foe).move_speed;
    let hero_ms0 = s.view(v).move_speed;
    s.hero(v)
        .cast_on(AbilityId::GRAVE_CHILL, foe)
        .until_cast_within(secs(1.0));
    assert!(s.view(foe).has_effect(EffectId::GRAVE_CHILL_DEBUFF));
    assert!(s.view(v).has_effect(EffectId::GRAVE_CHILL_BUFF));
    assert!(s.unit_view(fams[0]).has_effect(EffectId::GRAVE_CHILL_BUFF));
    assert_eq!(
        s.view(foe).move_speed - foe_ms0,
        Fixed::from_int(-(280 * 30 / 100))
    );
    assert_eq!(
        s.view(v).move_speed - hero_ms0,
        Fixed::from_ratio(285 * 30, 100)
    );

    // Linken's Sphere blocks Grave Chill.
    s.basic_dispel_debuffs(foe);
    s.hero(foe).item(ItemId::LINKENS_SPHERE);
    s.hero(v).refresh_hero(true, true);
    s.hero(v)
        .cast_on(AbilityId::GRAVE_CHILL, foe)
        .until_cast_within(secs(1.0));
    assert!(!s.view(foe).has_effect(EffectId::GRAVE_CHILL_DEBUFF));
}

#[test]
fn soul_assumption_charges_burst_talents_bkb_roshan_and_ignore_self_creep() {
    // 1. Accumulates 3 charges from 350 hero damage, L10R 3s CD, L15L 3 targets, L20R +30/charge.
    let (mut s, [v, foe]) = TestServer::arena_duel_facing(HeroId::VISAGE, HeroId::PUDGE, 500);
    s.hero(v)
        .level(20)
        .learn(AbilityId::SOUL_ASSUMPTION, 4)
        .talent(TalentSlot(1)) // L10R -1s CD (4 -> 3s)
        .talent(TalentSlot(2)) // L15L target_count = 3
        .talent(TalentSlot(5)); // L20R +30 dmg/charge
    s.disarm_all(&[v, foe], secs(30.0));

    let foe_pos = s.view(foe).pos;
    let extra1 = s.spawn_demo_melee_creep(v, Team::Dire, foe_pos + Vec2::from_ints(120, 0));
    let extra2 = s.spawn_demo_melee_creep(v, Team::Dire, foe_pos + Vec2::from_ints(-120, 0));

    // Real attributed hero damage: Dagon 2 deals 500 * 0.73 = 365 post-MR -> exact 3 Soul Assumption charges.
    s.hero(v).item("item_dagon_2");
    s.hero(v)
        .use_item_on("item_dagon_2", foe)
        .until_damage_on(foe);
    let mark = s.checkpoint();
    s.hero(v)
        .cast_on(AbilityId::SOUL_ASSUMPTION, foe)
        .until_cast_within(secs(1.0));
    let cd = s
        .view(v)
        .ability_cooldown_remaining(AbilityId::SOUL_ASSUMPTION);
    assert!(
        cd >= secs(2.7) && cd <= secs(3.1),
        "L10R must reduce Soul Assumption CD to 3s, got {cd:?}"
    );
    s.wait_for_no_projectiles(v, secs(2.0));
    let raw = 20 + 3 * (70 + 30);
    assert_eq!(
        s.events_for(v)
            .since(mark)
            .damaged(foe)
            .by_ability(AbilityId::SOUL_ASSUMPTION)
            .amounts(),
        vec![234]
    );
    assert_eq!(
        s.events_for(v)
            .since(mark)
            .damaged_unit(extra1.id())
            .by_ability(AbilityId::SOUL_ASSUMPTION)
            .amounts(),
        vec![raw]
    );
    assert_eq!(
        s.events_for(v)
            .since(mark)
            .damaged_unit(extra2.id())
            .by_ability(AbilityId::SOUL_ASSUMPTION)
            .amounts(),
        vec![raw]
    );

    // 2. BKB target takes 68 damage without recharging Soul Assumption.
    let (mut sb, [vb, foeb]) = TestServer::arena_duel_facing(HeroId::VISAGE, HeroId::PUDGE, 500);
    sb.hero(vb).level(7).learn(AbilityId::SOUL_ASSUMPTION, 4);
    sb.disarm_all(&[vb, foeb], secs(30.0));
    sb.activate_bkb(foeb);
    sb.hero(foeb).item("item_dagon_2");
    sb.hero(foeb)
        .use_item_on("item_dagon_2", vb)
        .until_damage_on(vb);
    // Drop Dagon so Pudge's INT/magic resistance returns to base 27% for exact 68 post-BKB damage.
    let foeb_p = sb.view(foeb).pos;
    sb.hero(foeb).drop_item("item_dagon_2", foeb_p);
    let mb = sb.checkpoint();
    sb.hero(vb)
        .cast_on(AbilityId::SOUL_ASSUMPTION, foeb)
        .until_cast_within(secs(1.0));
    sb.wait_for_no_projectiles(vb, secs(2.0));
    assert_eq!(
        sb.events_for(vb)
            .since(mb)
            .damaged(foeb)
            .by_ability(AbilityId::SOUL_ASSUMPTION)
            .amounts(),
        vec![68]
    );
    // Re-cast immediately with 0 charges: deals base 20 (mitigated through 27% + 60% -> 6), not charged!
    sb.hero(vb).refresh_hero(true, true);
    let mb2 = sb.checkpoint();
    sb.hero(vb)
        .cast_on(AbilityId::SOUL_ASSUMPTION, foeb)
        .until_cast_within(secs(1.0));
    sb.wait_for_no_projectiles(vb, secs(2.0));
    assert!(
        sb.events_for(vb)
            .since(mb2)
            .damaged(foeb)
            .by_ability(AbilityId::SOUL_ASSUMPTION)
            .total()
            <= 10,
        "Soul Assumption bolt must not recharge itself"
    );

    // 3. Self-damage and lane creep damage give 0 charges, while Roshan damage gives charges!
    let (mut sr, [vr, foer]) = TestServer::arena_duel_facing(HeroId::VISAGE, HeroId::PUDGE, 500);
    sr.hero(vr).level(7).learn(AbilityId::SOUL_ASSUMPTION, 4);
    sr.disarm_all(&[vr, foer], secs(30.0));
    let creep = sr.spawn_demo_melee_creep(vr, Team::Dire, ARENA_WEST + Vec2::from_ints(120, 0));
    sr.hero(foer).damage(120, DamageKind::Pure); // self-damage
    sr.unit(creep).damage_on(vr, 120, DamageKind::Pure); // lane creep damage
    let mr0 = sr.checkpoint();
    sr.hero(vr)
        .cast_on(AbilityId::SOUL_ASSUMPTION, foer)
        .until_cast_within(secs(1.0));
    sr.wait_for_no_projectiles(vr, secs(2.0));
    let base_zero_charge = sr
        .events_for(vr)
        .since(mr0)
        .damaged(foer)
        .by_ability(AbilityId::SOUL_ASSUMPTION)
        .total();
    assert!(
        base_zero_charge <= 20,
        "self and creep damage must grant 0 Soul Assumption charges, got dmg={base_zero_charge}"
    );

    // Move near Roshan on DOTA_ID and provoke Roshan to hit Visage -> grants Soul Assumption charges!
    let (mut srosh, [vrosh, foerosh]) =
        TestServer::arena_duel_facing(HeroId::VISAGE, HeroId::PUDGE, 500);
    srosh
        .hero(vrosh)
        .level(7)
        .learn(AbilityId::SOUL_ASSUMPTION, 4);
    srosh.disarm_all(&[foerosh], secs(30.0));
    let (roshan, rosh_pos) = srosh.find_roshan_in_pit(vrosh);
    srosh.hero(vrosh).at(rosh_pos + Vec2::from_ints(120, 0));
    srosh.hero(foerosh).at(rosh_pos + Vec2::from_ints(350, 0));
    let m_rosh_hits = srosh.checkpoint();
    srosh.hero(vrosh).attack(roshan).until_hit_within(secs(2.0));
    srosh.hero(vrosh).hold();
    srosh.wait_until(secs(6.0), "Roshan damages Visage >= 110", |srv| {
        srv.events_for(vrosh)
            .since(m_rosh_hits)
            .damaged(vrosh)
            .total()
            >= 110
    });
    let mr1 = srosh.checkpoint();
    srosh
        .hero(vrosh)
        .cast_on(AbilityId::SOUL_ASSUMPTION, foerosh)
        .until_cast_within(secs(1.0));
    srosh.wait_for_no_projectiles(vrosh, secs(2.0));
    let rosh_charged = srosh
        .events_for(vrosh)
        .since(mr1)
        .damaged(foerosh)
        .by_ability(AbilityId::SOUL_ASSUMPTION)
        .total();
    assert!(
        rosh_charged > base_zero_charge + 30,
        "Roshan damage must grant Soul Assumption charge ({rosh_charged} vs {base_zero_charge})"
    );
}

#[test]
fn gravekeepers_cloak_layers_aura_break_and_recovery_talent() {
    let (mut s, [v, foe]) = TestServer::arena_duel_facing(HeroId::VISAGE, HeroId::PUDGE, 400);
    s.hero(v)
        .level(25)
        .learn(AbilityId::GRAVEKEEPERS_CLOAK, 4)
        .learn(AbilityId::SUMMON_FAMILIARS, 1)
        .talent(TalentSlot(7)); // L25R -2s recovery (4s -> 2s)
    s.disarm_all(&[v, foe], secs(30.0));

    s.hero(v)
        .cast(AbilityId::SUMMON_FAMILIARS)
        .until_cast_within(secs(1.0));
    let fam = s.controlled_units(v, |u| {
        u.summoned_by == Some(Inflictor::Ability(AbilityId::SUMMON_FAMILIARS))
    })[0];
    assert!(s.view(v).has_effect(EffectId::GRAVEKEEPERS_CLOAK));
    assert!(
        s.unit_view(fam)
            .has_effect(EffectId::GRAVEKEEPERS_CLOAK_AURA)
    );

    // At 4 layers (80% DR), attributed hero damage (Dagon 5: 800 * 0.73 * 0.20 = 117 >= 40)
    // is reduced by 80% and sheds 1 layer -> 3 layers (60% DR).
    let m1 = s.checkpoint();
    s.hit_with_dagon(foe, v);
    let d1 = s.events_for(v).since(m1).damaged(v).total();
    assert!(
        (100..=130).contains(&d1),
        "4 Cloak layers (80% DR) cut Dagon 5 (800 Magical) to ~117, got {d1}"
    );
    // Probe 3 layers (60% DR) with 50 Pure (< 40 threshold so no layer sheds): 50 -> 20.
    let m_probe = s.checkpoint();
    s.hero(foe).damage_on(v, 50, DamageKind::Pure);
    assert_eq!(s.events_for(v).since(m_probe).damaged(v).total(), 20);

    // With L25R, lost layer recovers in 2s -> back to 4 layers (80% DR): 50 Pure -> 10.
    s.advance(secs(2.3));
    let m_rec = s.checkpoint();
    s.hero(foe).damage_on(v, 50, DamageKind::Pure);
    assert_eq!(s.events_for(v).since(m_rec).damaged(v).total(), 10);

    // Break preserves 80% DR of existing 4 layers while disabling new layer recovery.
    s.hero(foe).clear_modifiers(foe);
    s.apply_silver_edge_break(v);
    s.disarm_all(&[v, foe], secs(30.0));
    let m2 = s.checkpoint();
    s.hero(foe).damage_on(v, 200, DamageKind::Pure);
    let broken_dmg = s.events_for(v).since(m2).damaged(v).total();
    // Silver Edge attack itself may have shed 1 layer if >= 40 damage (leaving 3 layers = 60% DR -> 80)
    // OR 4 layers = 80% DR -> 40. Either way DR is preserved (<= 80, strictly less than 200)!
    assert!(
        broken_dmg <= 80,
        "Break must preserve existing Cloak layer DR (200 Pure -> {broken_dmg})"
    );
}

#[test]
fn summon_familiars_recast_stone_form_independent_cd_recall_last_hit_and_talents() {
    let (mut s, [v, foe]) = TestServer::arena_duel_facing(HeroId::VISAGE, HeroId::PUDGE, 150);
    s.hero(v)
        .level(25)
        .learn(AbilityId::SUMMON_FAMILIARS, 3)
        .talent(TalentSlot(4)) // L20L -1 armor/hit
        .talent(TalentSlot(6)); // L25L +1 Familiar (3 total)
    let dmg0 = s.view(v).attack_damage_min;

    s.hero(v)
        .cast(AbilityId::SUMMON_FAMILIARS)
        .until_cast_within(secs(1.0));
    let cd_summon = s
        .view(v)
        .ability_cooldown_remaining(AbilityId::SUMMON_FAMILIARS);
    assert!(
        cd_summon >= secs(99.0) && cd_summon <= secs(100.1),
        "L3 Summon Familiars CD is 100s, got {cd_summon:?}"
    );
    let fams1 = s.controlled_units(v, |u| {
        u.summoned_by == Some(Inflictor::Ability(AbilityId::SUMMON_FAMILIARS))
    });
    assert_eq!(fams1.len(), 3);
    let fam_dmg0 = s.unit_view(fams1[0]).attack_damage_min;
    s.hero(v).talent(TalentSlot(0)); // L10L +6 damage to Visage and Familiars
    assert_eq!(s.view(v).attack_damage_min, dmg0 + 6);
    assert_eq!(s.unit_view(fams1[0]).attack_damage_min, fam_dmg0 + 6);

    // Recast replaces old Familiars without exceeding cap.
    s.hero(v).refresh_hero(true, true);
    s.hero(v)
        .cast(AbilityId::SUMMON_FAMILIARS)
        .until_cast_within(secs(1.0));
    let fams2 = s.controlled_units(v, |u| {
        u.summoned_by == Some(Inflictor::Ability(AbilityId::SUMMON_FAMILIARS))
    });
    assert_eq!(fams2.len(), 3);
    assert!(
        s.try_unit_view(fams1[0]).is_none(),
        "recast replaces old Familiars"
    );

    // L20L: Single Familiar attack applies -1 armor stack (move others away so only fams2[0] hits).
    s.disarm_all(&[v, foe], secs(60.0));
    s.hero(v).hold();
    for &f in &fams2[1..] {
        s.unit(f).at(ARENA_WEST + Vec2::from_ints(-500, 0)).hold();
    }
    s.unit(fams2[0])
        .at(ARENA_WEST + Vec2::from_ints(-500, 0))
        .hold();
    s.wait_for_effect_end(foe, EffectId::VISAGE_ARMOR_REDUCTION, secs(8.0));
    let foe_p = s.view(foe).pos;
    s.unit(fams2[0]).at(foe_p + Vec2::from_ints(-120, 0));
    let armor0 = s.view(foe).armor;
    s.unit(fams2[0]).attack(foe).until_hit_within(secs(2.0));
    s.unit(fams2[0])
        .at(ARENA_WEST + Vec2::from_ints(-500, 0))
        .hold();
    assert!(s.view(foe).has_effect(EffectId::VISAGE_ARMOR_REDUCTION));
    assert_eq!(armor0 - s.view(foe).armor, Fixed::ONE);

    // Familiar last hit credits Visage gold and last_hits.
    let fam_pos = s.unit_view(fams2[0]).pos;
    let creep = s.spawn_demo_melee_creep(v, Team::Dire, fam_pos + Vec2::from_ints(120, 0));
    s.deal_damage_unit(v, creep, 520, DamageKind::Pure);
    let gold0 = s.player(v).gold();
    let cs0 = s.player(v).creep_score.map_or(0, |c| c.last_hits);
    s.unit(fams2[0]).attack(creep);
    s.wait_for_unit_gone(creep, secs(3.0));
    assert!(
        s.player(v).gold() > gold0,
        "Familiar kill awards gold to Visage"
    );
    assert_eq!(s.player(v).creep_score.map_or(0, |c| c.last_hits), cs0 + 1);

    // Independent Stone Form cooldowns and Recall preserving Summon Familiars cooldown.
    let far = ARENA_WEST + Vec2::from_ints(600, 0);
    s.unit(fams2[0]).at(far);
    s.hero(v).toggle_auto(AbilityId::STONE_FORM_SELF_CAST);
    s.hero(v)
        .cast_on(AbilityId::STONE_FORM_SELF_CAST, far)
        .until_cast_within(secs(1.0));
    s.wait_for_unit_effect(fams2[0], EffectId::FAMILIAR_STONE_FORM, secs(1.0));
    // Nearest remaining familiar drops on foe and stuns!
    let foe_p2 = s.view(foe).pos;
    s.unit(fams2[1]).at(foe_p2);
    let mark_sf = s.checkpoint();
    s.hero(v)
        .cast(AbilityId::STONE_FORM_SELF_CAST)
        .until_cast_within(secs(1.0));
    s.wait_for_effect(foe, EffectId::STUNNED, secs(1.0));
    assert!(s.events_for(v).since(mark_sf).damaged(foe).total() > 0);

    // Toggle alt-cast on Summon Familiars to Recall, then toggle back off to observe preserved Summon CD.
    s.advance(secs(6.5));
    let cd_before_recall = s
        .view(v)
        .ability_cooldown_remaining(AbilityId::SUMMON_FAMILIARS);
    s.hero(v).toggle_auto(AbilityId::SUMMON_FAMILIARS);
    s.hero(v)
        .cast(AbilityId::SUMMON_FAMILIARS)
        .until_cast_within(secs(1.0));
    assert!(
        s.view(v)
            .ability_cooldown_remaining(AbilityId::SUMMON_FAMILIARS)
            <= secs(10.5),
        "alt-cast Recall displays its own 10s cooldown while toggled on"
    );
    s.hero(v).toggle_auto(AbilityId::SUMMON_FAMILIARS);
    let cd_after_recall = s
        .view(v)
        .ability_cooldown_remaining(AbilityId::SUMMON_FAMILIARS);
    assert!(
        cd_after_recall <= cd_before_recall && cd_after_recall > secs(50.0),
        "Recall must preserve Summon Familiars cooldown ({cd_before_recall:?} -> {cd_after_recall:?})"
    );
    s.wait_until(secs(4.5), "Recalled Familiar arrives at Visage", |srv| {
        srv.unit_view(fams2[0])
            .pos
            .within(srv.view(v).pos, Fixed::from_int(120))
    });
}

#[test]
fn stone_form_shard_cloak_cast_silent_as_the_grave_and_reset_teardown() {
    let (mut s, [v, foe]) = TestServer::arena_duel_facing(HeroId::VISAGE, HeroId::PUDGE, 550);
    s.hero(v)
        .level(18)
        .learn(AbilityId::GRAVEKEEPERS_CLOAK, 4)
        .learn(AbilityId::SUMMON_FAMILIARS, 3);
    s.disarm_all(&[foe], secs(60.0));

    // Cloak is passive before Shard; Shard makes it active (125 mana, 65s CD).
    assert!(s.view(v).ability(AbilityId::GRAVEKEEPERS_CLOAK).passive);

    // Innate Silent as the Grave: L18 CD = 45.5 - 0.5*18 = 36.5s; ends on attack launch BEFORE hit!
    s.hero(v)
        .cast(AbilityId::SUMMON_FAMILIARS)
        .until_cast_within(secs(1.0));
    let fams = s.controlled_units(v, |u| {
        u.summoned_by == Some(Inflictor::Ability(AbilityId::SUMMON_FAMILIARS))
    });
    for &fam in &fams {
        s.unit(fam).stop();
    }
    s.hero(v)
        .cast(AbilityId::SILENT_AS_THE_GRAVE)
        .until_cast_within(secs(1.0));
    let satg_cd = s
        .view(v)
        .ability_cooldown_remaining(AbilityId::SILENT_AS_THE_GRAVE);
    assert!(
        satg_cd >= secs(36.0) && satg_cd <= secs(36.6),
        "L18 Silent as the Grave CD is 36.5s, got {satg_cd:?}"
    );
    assert!(s.view(v).has_effect(EffectId::SILENT_AS_THE_GRAVE));
    assert!(!s.view(v).is_invisible(), "no invis without Scepter");

    let foe_hp0 = s.view(foe).hp;
    s.hero(v).attack(foe);
    s.wait_for_effect_end(v, EffectId::SILENT_AS_THE_GRAVE, secs(1.5));
    assert_eq!(
        s.view(foe).hp,
        foe_hp0,
        "Silent as the Grave ends on attack launch before projectile lands"
    );
    assert!(s.view(v).has_effect(EffectId::SILENT_AS_THE_GRAVE_BONUS));
    for &fam in &fams {
        assert!(s.unit_view(fam).has_effect(EffectId::SILENT_AS_THE_GRAVE));
        assert!(
            s.unit_view(fam)
                .has_effect(EffectId::SILENT_AS_THE_GRAVE_BONUS)
        );
    }
    s.hero(v).stop();

    // Scepter upgrades Silent as the Grave with Invisibility.
    s.hero(v).scepter().refresh_hero(true, true);
    s.hero(v)
        .cast(AbilityId::SILENT_AS_THE_GRAVE)
        .until_cast_within(secs(1.0));
    assert!(
        s.view(v).is_invisible(),
        "Scepter Silent as the Grave grants invis"
    );

    // Shard activates Gravekeeper's Cloak directly as Stone Form (125 mana, 65s CD, invuln, 41 dmg through BKB).
    s.hero(v).shard().at(ARENA_WEST).refresh_hero(true, true);
    s.hero(foe).at(ARENA_WEST + Vec2::from_ints(150, 0));
    let cloak_ab = s.view(v).ability(AbilityId::GRAVEKEEPERS_CLOAK);
    assert!(!cloak_ab.passive, "Shard makes Cloak active");
    assert_eq!(cloak_ab.mana_cost, Some(125));
    assert_eq!(
        s.view(v).ability_level(AbilityId::STONE_FORM_SELF_CAST),
        Some(3)
    );

    s.activate_bkb(foe);
    let m_sf = s.checkpoint();
    s.hero(v)
        .cast(AbilityId::GRAVEKEEPERS_CLOAK)
        .until_cast_within(secs(1.0));
    let cloak_cd = s
        .view(v)
        .ability_cooldown_remaining(AbilityId::GRAVEKEEPERS_CLOAK);
    assert!(
        cloak_cd >= secs(64.5) && cloak_cd <= secs(65.1),
        "Shard Cloak Stone Form CD is 65s, got {cloak_cd:?}"
    );
    s.wait_for_effect(v, EffectId::VISAGE_STONE_FORM, secs(1.0));
    assert!(s.view(v).is_invulnerable());
    assert!(!s.view(foe).is_stunned());
    assert_eq!(
        s.events_for(v)
            .since(m_sf)
            .damaged(foe)
            .by_ability(AbilityId::CLOAK_STONE_FORM)
            .amounts(),
        vec![41]
    );

    // ResetHero despawns all Familiars cleanly.
    s.hero(v).reset_hero();
    assert!(
        s.controlled_units(v, |u| {
            u.summoned_by == Some(Inflictor::Ability(AbilityId::SUMMON_FAMILIARS))
        })
        .is_empty()
    );
}
