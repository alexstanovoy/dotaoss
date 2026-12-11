//! Pugna (`npc_dota_hero_pugna`) black-box causal E2E tests.

use bota_proto::{
    AbilityId as Ab, Attribute, DamageKind, EffectId as Ef, HeroId, ItemId, ItemSlot, Order,
    StatusFlags, Target, Team, UnitKind,
};
use bota_testkit::{
    ARENA_EAST, ARENA_WEST, DurationExt, Seat, TestServer, arena_east, assert_duration_approx, item,
};

use crate::{
    RIVER, arena, assert_no_dmg_by, dmg_by, draft_arena, fx, passive_arena, pt, solo_mid,
    solo_mid_passive,
};

#[test]
fn pugna_l1_stats_and_ability_layout() {
    let (s, [pugna, _]) = arena([
        Seat::rad(HeroId::PUGNA),
        Seat::dire(HeroId::PUDGE).east(400),
    ]);
    let st = s.view(pugna);
    assert_eq!(
        (
            st.primary,
            st.attributes.strength,
            st.attributes.agility,
            st.attributes.intelligence,
            st.move_speed,
            st.attack_range,
        ),
        (
            Some(Attribute::Intelligence),
            fx(19),
            fx(16),
            fx(29),
            fx(325),
            fx(600),
        )
    );
    assert_eq!(
        st.ability_bar(),
        vec![
            Ab::NETHER_BLAST,
            Ab::DECREPIFY,
            Ab::NETHER_WARD,
            Ab::LIFE_DRAIN
        ]
    );
}

#[test]
fn nether_blast_delay_bkb_structures_talents_and_edda_fifth_rank() {
    let (mut s, [pugna, foe]) = TestServer::arena([
        Seat::rad(HeroId::PUGNA)
            .level(7)
            .learn(Ab::NETHER_BLAST, 4)
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .east(350)
            .item("item_black_king_bar")
            .no_auto_attack(),
    ])
    .immortal_structures(false)
    .build();

    // L4 Nether Blast waits 0.8s delay before dealing 234 Magical damage (320 * 73%).
    let m1 = s.checkpoint();
    s.hero(pugna)
        .cast_on(Ab::NETHER_BLAST, arena_east(350))
        .until_cast();
    s.advance(300.ms());
    s.events_for(pugna).since(m1).damaged(foe).assert_none();
    s.wait_for_damage_on(pugna, foe, 1.s());
    let dmg = s
        .events_for(pugna)
        .since(m1)
        .damaged(foe)
        .by(Ab::NETHER_BLAST)
        .total();
    assert_eq!(dmg, 234);

    // 7.42a BKB: Magical damage lands mitigated.
    s.hero(pugna).refresh();
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    assert!(
        dmg_by(&mut s, pugna, foe, Ab::NETHER_BLAST, |s| {
            s.hero(pugna)
                .cast_on(Ab::NETHER_BLAST, arena_east(350))
                .until_cast();
            s.wait_for_damage_on(pugna, foe, 1.2.s());
        }) > 0
    );

    // Structure damage (65% of 320 = 208) on real Dire tower.
    let tower = s.tower(pugna, Team::Dire, 1, 1);
    let (t_pos, t_hp0) = (s.unit_view(tower).pos, s.unit_view(tower).hp);
    s.hero(pugna)
        .at(t_pos + pt(-250, 0))
        .refresh()
        .cast_on(Ab::NETHER_BLAST, t_pos)
        .until_cast();
    s.advance(1.1.s());
    assert!(t_hp0 - s.unit_view(tower).hp >= 150);

    // L10R reduces CD 5s -> 4s; Eldwurm's Edda raises rank 4 -> 5.
    s.wait_status_end(foe, StatusFlags::DEBUFF_IMMUNE);
    s.hero(pugna)
        .at(ARENA_WEST)
        .level(25)
        .talent("special_bonus_unique_pugna_4")
        .item(ItemId::ELDWURMS_EDDA)
        .consume_edda(Ab::NETHER_BLAST)
        .refresh();
    s.hero(foe).at(arena_east(350)).refresh();
    let edda_dmg = dmg_by(&mut s, pugna, foe, Ab::NETHER_BLAST, |s| {
        s.hero(pugna)
            .cast_on(Ab::NETHER_BLAST, arena_east(350))
            .until_cast();
        // On the 30 Hz tick grid the duration is exact.
        assert_duration_approx(
            s.view(pugna).ability_cooldown_remaining(Ab::NETHER_BLAST),
            4.s(),
            0.ms(),
            "L10R Nether Blast CD (4s)",
        );
        s.wait_for_damage_on(pugna, foe, 1.2.s());
    });
    assert!(edda_dmg > dmg);
}

#[test]
fn decrepify_enemy_ally_bkb_ward_and_linkens() {
    let (mut s, [pugna, foe]) = arena([
        Seat::rad(HeroId::PUGNA)
            .level(15)
            .skills(&[(Ab::DECREPIFY, 4), (Ab::NETHER_WARD, 4)])
            .item("item_black_king_bar"),
        Seat::dire(HeroId::PUDGE)
            .east(400)
            .items([ItemId::LOTUS_ORB, ItemId::LINKENS_SPHERE]),
    ]);

    // 1. Linken's blocks Decrepify; second cast lands (ethereal, disarmed, -MR, -MS); Lotus dispels.
    s.hero(pugna).cast_on(Ab::DECREPIFY, foe).until_cast();
    s.expect_no_effect(foe, Ef::PUGNA_DECREPIFY);
    let (mr0, ms0) = (s.view(foe).magic_resist_bp(), s.view(foe).move_speed);
    s.hero(pugna)
        .refresh_hero(true, true)
        .cast_on(Ab::DECREPIFY, foe)
        .until_cast();
    assert!(s.view(foe).is_ethereal() && s.view(foe).is_disarmed());
    assert!(s.view(foe).magic_resist_bp() < mr0 && s.view(foe).move_speed < ms0);
    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();
    s.expect_no_effect(foe, Ef::PUGNA_DECREPIFY);

    // 2. Ally Decrepify: ethereal, NO MR penalty, L15R +30% MS; BKB overrides physical immunity.
    s.hero(pugna)
        .talent("special_bonus_unique_pugna_decrepify_ally_movespeed")
        .refresh_hero(true, true);
    let (self_mr0, self_ms0) = (s.view(pugna).magic_resist_bp(), s.view(pugna).move_speed);
    s.hero(pugna).cast_on(Ab::DECREPIFY, pugna).until_cast();
    assert!(
        s.view(pugna).is_ethereal()
            && s.view(pugna).magic_resist_bp() == self_mr0
            && s.view(pugna).move_speed > self_ms0
    );
    s.hero(pugna).use_item("item_black_king_bar").until_cast();
    let hp_bkb = s.view(pugna).hp;
    s.hero(foe).damage_on(pugna, 100, DamageKind::Physical);
    assert!(s.view(pugna).hp < hp_bkb);

    // 3. Can Decrepify own Nether Ward.
    s.hero(pugna)
        .refresh_hero(true, true)
        .cast_on(Ab::NETHER_WARD, arena_east(100))
        .until_cast();
    let ward = s.require_unit(pugna, |u| {
        u.kind == UnitKind::WardCombat && u.team == pugna.team()
    });
    s.hero(pugna).cast_on(Ab::DECREPIFY, ward).until_cast();
    assert!(s.unit_view(ward).has_effect(Ef::PUGNA_DECREPIFY_ALLY));

    // 4. Enemy Decrepify cast during short Debuff Immunity activates when immunity ends.
    s.hero(foe).spell_immune(400.ms());
    s.hero(pugna)
        .refresh_hero(true, true)
        .cast_on(Ab::DECREPIFY, foe)
        .until_cast();
    s.expect_effect(foe, Ef::PUGNA_DECREPIFY);
    assert!(!s.view(foe).is_ethereal());
    s.wait_status_end(foe, StatusFlags::DEBUFF_IMMUNE);
    assert!(s.view(foe).is_ethereal() && s.view(foe).is_disarmed());
}

#[test]
fn nether_ward_shard_range_zap_and_replacement() {
    let (mut s, [pugna, foe]) = arena([
        Seat::rad(HeroId::PUGNA).level(7).learn(Ab::NETHER_WARD, 4),
        Seat::dire(HeroId::LION)
            .east(400)
            .level(7)
            .learn(Ab::EARTH_SPIKE, 4),
    ]);
    s.hero(pugna).root_self(15.s());

    let _ = s.hero(pugna).cast_on(Ab::NETHER_WARD, arena_east(300));
    s.advance(400.ms());
    assert!(
        s.find_unit(pugna, |u| u.kind == UnitKind::WardCombat
            && u.team == pugna.team())
            .is_none()
    );

    s.hero(pugna)
        .stop()
        .shard()
        .cast_on(Ab::NETHER_WARD, arena_east(300))
        .until_cast();
    let ward1 = s.require_unit(pugna, |u| {
        u.kind == UnitKind::WardCombat && u.team == pugna.team()
    });
    assert_eq!(s.unit_view(ward1).max_hp, 24);
    s.wait_effect(foe, Ef::PUGNA_NETHER_WARD_AURA);

    assert!(
        dmg_by(&mut s, pugna, foe, Ab::NETHER_WARD, |s| {
            s.hero(foe).cast_on(Ab::EARTH_SPIKE, pugna).until_cast();
            s.wait_status(pugna, StatusFlags::STUNNED);
            s.wait_status_end(pugna, StatusFlags::STUNNED);
        }) > 150
    );

    s.hero(pugna)
        .refresh()
        .cast_on(Ab::NETHER_WARD, arena_east(100))
        .until_cast();
    assert!(s.try_unit_view(ward1).is_none());
}

#[test]
fn nether_ward_does_not_zap_huskar_blood_magic() {
    let (mut s, [pugna, huskar]) = draft_arena(
        [
            (
                [Ab::NETHER_BLAST, Ab::DECREPIFY, Ab::NETHER_WARD],
                Ab::LIFE_DRAIN,
            ),
            (
                [Ab::FIREBLAST, Ab::BURNING_SPEAR, Ab::BERSERKERS_BLOOD],
                Ab::LIFE_BREAK,
            ),
        ],
        [
            Seat::rad(HeroId::PUGNA).east(0).learn(Ab::NETHER_WARD, 1),
            Seat::dire(HeroId::HUSKAR).east(350).learn(Ab::FIREBLAST, 1),
        ],
    );
    s.hero(pugna)
        .cast_on(Ab::NETHER_WARD, arena_east(80))
        .until_cast();
    assert_no_dmg_by(&mut s, pugna, huskar, Ab::NETHER_WARD, |s| {
        s.hero(huskar).cast_on(Ab::FIREBLAST, pugna).until_cast();
    });
}

#[test]
fn life_drain_oblivion_savant_shard_refract_scepter_and_reset() {
    let (mut s, [pugna, foe]) = passive_arena([
        Seat::rad(HeroId::PUGNA)
            .level(18)
            .max_abilities()
            .shard()
            .items([ItemId::CLARITY, ItemId::METEOR_HAMMER]),
        Seat::dire(HeroId::PUDGE).east(400).level(18),
    ]);

    // 1. Oblivion Savant allows spell + non-channeled item during Life Drain; Meteor Hammer cancels.
    s.hero(pugna).set_pools(60, 50);
    let (pugna_hp0, foe_hp0) = (s.view(pugna).hp, s.view(foe).hp);
    s.hero(pugna).cast_on(Ab::LIFE_DRAIN, foe).until_cast();
    assert!(s.view(pugna).is_channeling());
    s.hero(pugna)
        .cast_on(Ab::NETHER_BLAST, arena_east(400))
        .until_cast();
    s.hero(pugna)
        .use_item_on(ItemId::CLARITY, pugna)
        .until_cast();
    assert!(s.view(pugna).is_channeling());
    s.advance(1.5.s());
    assert!(s.view(foe).hp < foe_hp0 - 300 && s.view(pugna).hp > pugna_hp0);

    s.hero(pugna)
        .use_item_on(ItemId::METEOR_HAMMER, arena_east(400))
        .until_cast();
    s.expect_no_effect(foe, Ef::PUGNA_LIFE_DRAIN);

    // 2. Shard Life Drain on own Nether Ward refracts Magical damage onto nearby enemy hero.
    s.hero(pugna)
        .stop()
        .refresh()
        .cast_on(Ab::NETHER_WARD, arena_east(150))
        .until_cast();
    let ward = s.require_unit(pugna, |u| {
        u.kind == UnitKind::WardCombat && u.team == pugna.team()
    });
    assert!(
        dmg_by(&mut s, pugna, foe, Ab::LIFE_DRAIN, |s| {
            s.hero(pugna).cast_on(Ab::LIFE_DRAIN, ward).until_cast();
            s.advance(1.2.s());
        }) >= 100
    );

    // 3. Scepter Oblivion Savant: 2 recast charges; ResetHero cleans up wards cleanly.
    s.hero(pugna)
        .stop()
        .scepter()
        .refresh()
        .cast_on(Ab::NETHER_BLAST, arena_east(400))
        .until_cast();
    s.advance(350.ms());
    s.hero(pugna)
        .cast_on(Ab::NETHER_BLAST, arena_east(400))
        .until_cast();
    s.hero(pugna).reset_hero();
    assert!(s.try_unit_view(ward).is_none());
}

/// H3-016 (M12): `pugna_life_drain` has `health_to_mana_rate = 0` in 7.42a: draining a full-HP
/// low-mana ally neither restores ally mana nor deals self-damage to Pugna; damaged ally heals.
#[test]
fn pugna_life_drain_on_full_hp_ally_does_not_restore_mana_or_self_damage() {
    let (mut s, [pugna, axe, _]) = solo_mid_passive(
        39,
        [
            Seat::rad(HeroId::PUGNA).at(RIVER).level(19).max_abilities(),
            Seat::rad(HeroId::AXE)
                .at(RIVER + pt(200, 0))
                .level(19)
                .pools(100, 0),
            Seat::dire(HeroId::SVEN).at(RIVER + pt(1500, 0)).level(15),
        ],
    );
    let (pugna_hp0, ally_mana0) = (s.view(pugna).hp, s.view(axe).mana);
    assert_no_dmg_by(&mut s, pugna, pugna, Ab::LIFE_DRAIN, |s| {
        s.hero(pugna).cast_on(Ab::LIFE_DRAIN, axe).until_cast();
        s.advance(1.5.s());
    });
    assert!(s.view(pugna).hp >= pugna_hp0 && s.view(axe).mana - ally_mana0 <= 15);

    s.hero(axe).set_pools(40, 0);
    let ally_hp_low = s.view(axe).hp;
    s.advance(0.6.s());
    assert!(s.view(axe).hp > ally_hp_low + 50);
}

#[test]
fn life_drain_drains_strong_illusion_without_popping() {
    let (mut s, [pugna, ck]) = arena([
        Seat::rad(HeroId::PUGNA).level(6).learn(Ab::LIFE_DRAIN, 1),
        Seat::dire(HeroId::CHAOS_KNIGHT)
            .east(350)
            .level(6)
            .learn(Ab::PHANTASM, 1),
    ]);
    s.hero(ck).cast(Ab::PHANTASM).until_cast();
    s.advance(0.7.s());
    let ill = s.require_unit(ck, |u| u.is_illusion);
    s.unit(ill).stop();
    s.hero(ck).stop();
    s.hero(pugna).set_pools(50, 100);
    let (p_hp0, ill_hp0) = (s.view(pugna).hp, s.unit_view(ill).hp);
    s.hero(pugna).cast_on(Ab::LIFE_DRAIN, ill).until_cast();
    s.advance(1.s());
    assert!(s.try_unit_view(ill).is_some_and(|u| u.hp < ill_hp0) && s.view(pugna).hp > p_hp0 + 30);
}

#[test]
fn pugna_nether_ward_zaps_battery_assault_but_allows_pavise() {
    let (mut s, [pugna, cw, sven]) = arena([
        Seat::rad(HeroId::PUGNA).learn(Ab::NETHER_WARD, 1),
        Seat::dire(HeroId::RATTLETRAP)
            .east(450)
            .learn(Ab::BATTERY_ASSAULT, 1)
            .item("item_pavise"),
        Seat::dire(HeroId::SVEN).offset(550, 150),
    ]);
    let _ = s.hero(pugna).cast_on(Ab::NETHER_WARD, arena_east(110));
    s.wait_until(1.s(), "Nether Ward stands", |s| {
        s.view_of(pugna)
            .units()
            .any(|u| u.has_effect(Ef::PUGNA_NETHER_WARD))
    });
    assert_no_dmg_by(&mut s, cw, cw, Ab::NETHER_WARD, |s| {
        s.hero(cw)
            .use_item_on("item_pavise", sven)
            .until_effect(sven, Ef(182));
    });
    let mark = s.checkpoint();
    let _ = s.hero(cw).cast(Ab::BATTERY_ASSAULT);
    s.wait_until(1.s(), "Nether Ward zaps Clockwerk", |s| {
        s.events_for(cw)
            .since(mark)
            .damaged(cw)
            .by(Ab::NETHER_WARD)
            .any()
    });
}

#[test]
fn pugna_scepter_life_drain_keeps_both_enemy_links_active() {
    let (mut s, [pugna, axe, sven]) = arena([
        Seat::rad(HeroId::PUGNA)
            .item("item_ultimate_scepter")
            .learn(Ab::LIFE_DRAIN, 1),
        Seat::dire(HeroId::AXE).east(310),
        Seat::dire(HeroId::SVEN).offset(310, 150),
    ]);
    let _ = s.hero(pugna).cast_on(Ab::LIFE_DRAIN, axe);
    s.wait_until(1.s(), "first Life Drain ticks on Axe", |s| {
        s.events_for(axe)
            .damaged(axe)
            .by(Ab::LIFE_DRAIN)
            .positive()
            .any()
    });
    let mark = s.checkpoint();
    let _ = s.hero(pugna).cast_on(Ab::LIFE_DRAIN, sven);
    s.advance(1.s());
    assert!(
        s.events_for(axe)
            .since(mark)
            .damaged(axe)
            .by(Ab::LIFE_DRAIN)
            .positive()
            .count()
            >= 2
            && s.events_for(sven)
                .since(mark)
                .damaged(sven)
                .by(Ab::LIFE_DRAIN)
                .positive()
                .count()
                >= 2
    );
    s.expect_effect(axe, Ef::PUGNA_LIFE_DRAIN);
}

#[test]
fn pugna_life_drain_does_not_instantly_destroy_enemy_illusion() {
    let (mut s, [pugna, axe]) = passive_arena([
        Seat::rad(HeroId::PUGNA).level(18).max_abilities(),
        Seat::dire(HeroId::AXE)
            .at(ARENA_EAST)
            .level(18)
            .max_abilities()
            .item(ItemId::MANTA),
    ]);
    let ill = s.spawn_manta_illusions(axe)[0];
    let hp_before = s.unit_view(ill).hp;
    s.hero(pugna).cast_on(Ab::LIFE_DRAIN, ill).until_cast();
    s.advance(1.2.s());
    assert!(
        s.try_unit_view(ill)
            .is_some_and(|u| u.hp > 0 && u.hp < hp_before)
    );
}

#[test]
fn pugna_oblivion_savant_allows_blink_during_town_portal_scroll_without_cancelling_tp() {
    let (mut s, [pugna, _]) = passive_arena([
        Seat::rad(HeroId::PUGNA)
            .level(18)
            .max_abilities()
            .item(ItemId::BLINK_DAGGER),
        Seat::dire(HeroId::AXE).at(ARENA_EAST),
    ]);
    s.hero(pugna).refresh();
    let tower_pos = s
        .unit_view(s.nearest_tower(pugna, Team::Radiant, ARENA_WEST))
        .pos;
    s.hero(pugna).order(Order::Use {
        slot: ItemSlot::TOWN_PORTAL,
        target: Target::Pos(tower_pos),
    });
    s.wait_until(1.s(), "TP active", |s| {
        !s.view_of(pugna).teleports.is_empty()
    });
    s.hero(pugna)
        .use_item_on(ItemId::BLINK_DAGGER, ARENA_WEST + pt(0, 400))
        .until_cast();
    s.advance(170.ms());
    assert!(!s.view_of(pugna).teleports.is_empty());
}

#[test]
fn pugna_decrepify_on_debuff_immune_ally_does_not_disarm_them() {
    let (mut s, [pugna, axe, _]) = arena([
        Seat::rad(HeroId::PUGNA)
            .level(18)
            .max_abilities()
            .no_auto_attack(),
        Seat::rad(HeroId::AXE)
            .east(150)
            .level(18)
            .item("item_black_king_bar"),
        Seat::dire(HeroId::SVEN).east(2000).no_auto_attack(),
    ]);
    s.hero(axe)
        .hold()
        .use_item("item_black_king_bar")
        .until_cast();
    s.wait_status(axe, StatusFlags::MAGIC_IMMUNE);
    s.hero(pugna).cast_on(Ab::DECREPIFY, axe).until_cast();
    s.advance(0.35.s());
    s.expect_no_status(axe, StatusFlags::ETHEREAL);
    assert!(!s.view(axe).is_disarmed());
}

/// H3-014 (M6): `pugna_nether_ward` deals zap damage BEFORE the enemy spell takes effect.
#[test]
fn pugna_nether_ward_kills_caster_before_spell_effect_fires() {
    let (mut s, [pugna, sven, lina]) = solo_mid_passive(
        21,
        [
            Seat::rad(HeroId::PUGNA).at(RIVER).level(19).max_abilities(),
            Seat::rad(HeroId::SVEN).at(RIVER + pt(500, 0)).level(19),
            Seat::dire(HeroId::LINA)
                .at(RIVER + pt(950, 0))
                .level(19)
                .max_abilities()
                .pools(5, 100),
        ],
    );
    s.hero(pugna)
        .cast_on(Ab::NETHER_WARD, RIVER + pt(200, 0))
        .until_cast();
    let ally_hp_before = s.view(sven).hp;
    assert!(
        dmg_by(&mut s, pugna, lina, Ab::NETHER_WARD, |s| {
            s.hero(lina)
                .cast_on(Ab::LAGUNA_BLADE, sven)
                .until_death_of(lina);
            s.advance(0.5.s());
        }) > 0
    );
    assert!(!s.is_alive(lina) && s.view(sven).hp == ally_hp_before);
}

/// H3-017 (M8): Allied `pugna_decrepify` amplifies BOTH incoming and OUTGOING heals (+25% at lvl 4).
#[test]
fn pugna_decrepify_amplifies_ally_outgoing_heal() {
    let (mut s, [pugna, lion, axe, _]) = solo_mid(
        29,
        [
            Seat::rad(HeroId::PUGNA).at(RIVER).level(15).max_abilities(),
            Seat::rad(HeroId::LION)
                .at(RIVER + pt(150, 0))
                .level(15)
                .max_abilities()
                .item("item_mekansm"),
            Seat::rad(HeroId::AXE)
                .at(RIVER + pt(300, 0))
                .level(15)
                .pools(20, 100),
            Seat::dire(HeroId::SVEN).at(RIVER + pt(1500, 0)).level(15),
        ],
    );
    s.hero(pugna).cast_on(Ab::DECREPIFY, lion).until_cast();
    let healed = s
        .measure(axe, |s| {
            s.hero(lion).use_item("item_mekansm").until_cast();
        })
        .heals()
        .on(axe)
        .by(item("item_mekansm"))
        .amounts();
    assert_eq!(healed, [312]);
}
