//! Pugna (`npc_dota_hero_pugna`) black-box causal E2E tests.

use bota_proto::{
    AbilityId as Ab, Attribute, ControlKind, DamageKind, DraftedKit, EffectId as Ef, Fixed, HeroId,
    Inflictor, ItemId, SlotId, StatusFlags, Team, UnitKind, Vec2,
};
use bota_testkit::{ARENA_WEST, ScenarioBuilder, SeatSpec, assert_duration_approx, ms, secs};

const ALLY_200: Vec2 = Vec2::from_ints(8200, 5000);
const FOE_350: Vec2 = Vec2::from_ints(8350, 5000);
const FOE_400: Vec2 = Vec2::from_ints(8400, 5000);

#[test]
fn pugna_l1_stats_and_ability_layout() {
    let (s, [pugna, _foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::PUGNA).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(FOE_400),
        ])
        .build();
    let st = s.view(pugna);
    assert_eq!(st.primary, Some(Attribute::Intelligence));
    assert_eq!(st.attributes.strength, Fixed::from_int(19));
    assert_eq!(st.attributes.agility, Fixed::from_int(16));
    assert_eq!(st.attributes.intelligence, Fixed::from_int(29));
    assert_eq!(st.move_speed, Fixed::from_int(325));
    assert_eq!(st.attack_range, Fixed::from_int(600));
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
    let (mut s, [pugna, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .immortal_structures(false)
        .seats([
            SeatSpec::radiant(HeroId::PUGNA)
                .at(ARENA_WEST)
                .level(7)
                .learn(Ab::NETHER_BLAST, 4),
            SeatSpec::dire(HeroId::PUDGE)
                .at(FOE_350)
                .item("item_black_king_bar"),
        ])
        .build();
    s.hero(pugna)
        .control(pugna, ControlKind::Disarm, secs(20.0));
    s.hero(foe).control(foe, ControlKind::Disarm, secs(20.0));

    // L4 Nether Blast waits 0.8s delay before dealing ~234 Magical damage (320 * 73%).
    let m1 = s.checkpoint();
    s.hero(pugna)
        .cast_on(Ab::NETHER_BLAST, FOE_350)
        .until_cast();
    s.advance(ms(300));
    s.events_for(pugna).since(m1).damaged(foe).assert_none();
    s.wait_for_damage_on(pugna, foe, secs(1.0));
    let dmg = s
        .events_for(pugna)
        .since(m1)
        .damaged(foe)
        .by(Inflictor::Ability(Ab::NETHER_BLAST))
        .total();
    assert_eq!(dmg, 234);

    // 7.42a BKB: Magical damage lands mitigated.
    s.hero(pugna).refresh();
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let m_bkb = s.checkpoint();
    s.hero(pugna)
        .cast_on(Ab::NETHER_BLAST, FOE_350)
        .until_cast();
    s.wait_for_damage_on(pugna, foe, secs(1.2));
    s.events_for(pugna)
        .since(m_bkb)
        .damaged(foe)
        .by(Inflictor::Ability(Ab::NETHER_BLAST))
        .assert_any();

    // Structure damage (65% of 320 = 208) on real Dire tower, and Oblivion Savant spell amp on tower kill.
    let tower = s.tower(pugna, Team::Dire, 1, 1);
    let t_pos = s.unit_view(tower).pos;
    s.hero(pugna).at(t_pos + Vec2::from_ints(-250, 0)).refresh();
    let t_hp0 = s.unit_view(tower).hp;
    s.hero(pugna).cast_on(Ab::NETHER_BLAST, t_pos).until_cast();
    s.advance(secs(1.1));
    assert!(
        t_hp0 - s.unit_view(tower).hp >= 150,
        "Nether Blast must damage structures at 65% (~208)"
    );

    // L10R reduces CD 5s -> 4s; Eldwurm's Edda raises rank 4 -> 5 (320 -> 357 pre-MR -> ~261 post-27% MR).
    s.wait_for_status_end(foe, StatusFlags::DEBUFF_IMMUNE, secs(10.0));
    s.hero(pugna)
        .at(ARENA_WEST)
        .level(25)
        .talent("special_bonus_unique_pugna_4")
        .item("item_eldwurms_edda")
        .consume_edda(Ab::NETHER_BLAST)
        .refresh();
    s.hero(foe).at(FOE_350).refresh();
    let m_edda = s.checkpoint();
    s.hero(pugna)
        .cast_on(Ab::NETHER_BLAST, FOE_350)
        .until_cast();
    assert_duration_approx(
        s.view(pugna).ability_cooldown_remaining(Ab::NETHER_BLAST),
        secs(4.0),
        ms(150),
        "L10R Nether Blast CD (4s)",
    );
    s.wait_for_damage_on(pugna, foe, secs(1.2));
    let edda_dmg = s
        .events_for(pugna)
        .since(m_edda)
        .damaged(foe)
        .by(Inflictor::Ability(Ab::NETHER_BLAST))
        .total();
    assert!(
        edda_dmg > dmg,
        "Eldwurm's Edda 5th rank Nether Blast deals more damage ({edda_dmg} > {dmg})"
    );
}

#[test]
fn decrepify_enemy_ally_bkb_ward_and_linkens() {
    let (mut s, [pugna, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::PUGNA)
                .at(ARENA_WEST)
                .level(15)
                .learn(Ab::DECREPIFY, 4)
                .learn(Ab::NETHER_WARD, 4)
                .item("item_black_king_bar"),
            SeatSpec::dire(HeroId::PUDGE)
                .at(FOE_400)
                .item(ItemId::LOTUS_ORB)
                .item(ItemId::LINKENS_SPHERE),
        ])
        .build();

    // 1. Linken's Sphere blocks Decrepify on enemy; second cast lands (ethereal, disarmed, -MR, -MS).
    s.hero(pugna).cast_on(Ab::DECREPIFY, foe).until_cast();
    assert!(
        !s.view(foe).has_effect(Ef::PUGNA_DECREPIFY),
        "Linken's blocks Decrepify"
    );
    let mr0 = s.view(foe).magic_resist_bp();
    let ms0 = s.view(foe).move_speed;
    s.hero(pugna)
        .refresh_hero(true, true)
        .cast_on(Ab::DECREPIFY, foe)
        .until_cast();
    assert!(s.view(foe).is_ethereal());
    assert!(s.view(foe).is_disarmed());
    assert!(s.view(foe).magic_resist_bp() < mr0);
    assert!(s.view(foe).move_speed < ms0);

    // Basic dispel (Lotus Orb) removes Decrepify.
    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();
    assert!(!s.view(foe).has_effect(Ef::PUGNA_DECREPIFY));

    // 2. Ally Decrepify: ethereal, NO MR penalty, L15R +30% MS; under BKB does NOT block physical damage.
    s.hero(pugna)
        .talent("special_bonus_unique_pugna_decrepify_ally_movespeed")
        .refresh_hero(true, true);
    let self_mr0 = s.view(pugna).magic_resist_bp();
    let self_ms0 = s.view(pugna).move_speed;
    s.hero(pugna).cast_on(Ab::DECREPIFY, pugna).until_cast();
    assert!(s.view(pugna).is_ethereal());
    assert_eq!(
        s.view(pugna).magic_resist_bp(),
        self_mr0,
        "Ally Decrepify keeps MR intact"
    );
    assert!(
        s.view(pugna).move_speed > self_ms0,
        "L15R grants ally +30% MS"
    );

    // BKB overrides ally ethereal physical immunity.
    s.hero(pugna).use_item("item_black_king_bar").until_cast();
    let hp_bkb = s.view(pugna).hp;
    s.hero(foe).damage_on(pugna, 100, DamageKind::Physical);
    assert!(
        s.view(pugna).hp < hp_bkb,
        "Ally Decrepify does not block physical damage during BKB"
    );

    // 3. Can Decrepify own Nether Ward.
    s.hero(pugna).refresh_hero(true, true);
    s.hero(pugna)
        .cast_on(Ab::NETHER_WARD, ARENA_WEST + Vec2::from_ints(100, 0))
        .until_cast();
    let ward_id = s
        .view_of(pugna)
        .units()
        .find(|u| u.kind == UnitKind::WardCombat && u.team == pugna.team())
        .expect("Nether Ward")
        .id;
    s.hero(pugna).cast_on(Ab::DECREPIFY, ward_id).until_cast();
    assert!(
        s.view_of(pugna)
            .unit(ward_id)
            .expect("ward")
            .has_effect(Ef::PUGNA_DECREPIFY_ALLY)
    );

    // 4. Enemy Decrepify cast during short Debuff Immunity activates when immunity ends.
    s.hero(foe).spell_immune(ms(400));
    s.hero(pugna)
        .refresh_hero(true, true)
        .cast_on(Ab::DECREPIFY, foe)
        .until_cast();
    assert!(s.view(foe).has_effect(Ef::PUGNA_DECREPIFY));
    assert!(!s.view(foe).is_ethereal());
    s.wait_for_status_end(foe, StatusFlags::DEBUFF_IMMUNE, secs(1.0));
    assert!(s.view(foe).is_ethereal() && s.view(foe).is_disarmed());
}

#[test]
fn nether_ward_shard_range_zap_replacement_blood_magic_and_edda() {
    let (mut s, [pugna, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::PUGNA)
                .at(ARENA_WEST)
                .level(7)
                .learn(Ab::NETHER_WARD, 4),
            SeatSpec::dire(HeroId::LION)
                .at(FOE_400)
                .level(7)
                .learn(Ab::EARTH_SPIKE, 4),
        ])
        .build();
    s.hero(pugna).control(pugna, ControlKind::Root, secs(15.0));

    // Base range 175: rooted Pugna cannot place ward at 300u without Shard; Shard extends to 375u.
    let at_300 = ARENA_WEST + Vec2::from_ints(300, 0);
    let _ = s.hero(pugna).cast_on(Ab::NETHER_WARD, at_300);
    s.advance(ms(400));
    assert!(
        s.view_of(pugna)
            .units()
            .find(|u| u.kind == UnitKind::WardCombat && u.team == pugna.team())
            .is_none()
    );

    s.hero(pugna)
        .stop()
        .shard()
        .cast_on(Ab::NETHER_WARD, at_300)
        .until_cast();
    let ward1 = s
        .view_of(pugna)
        .units()
        .find(|u| u.kind == UnitKind::WardCombat && u.team == pugna.team())
        .expect("Nether Ward");
    let ward1_id = ward1.id;
    assert_eq!(ward1.max_hp, 24, "L4 Nether Ward has 24 pips (6 hero hits)");
    s.wait_for_effect(foe, Ef::PUGNA_NETHER_WARD_AURA, secs(1.0));

    // Enemy casting a mana-cost spell triggers Nether Ward zap.
    let m_zap = s.checkpoint();
    s.hero(foe).cast_on(Ab::EARTH_SPIKE, pugna).until_cast();
    s.wait_for_status(pugna, StatusFlags::STUNNED, secs(2.0));
    s.wait_for_status_end(pugna, StatusFlags::STUNNED, secs(4.0));
    let zap1 = s
        .events_for(pugna)
        .since(m_zap)
        .damaged(foe)
        .by(Inflictor::Ability(Ab::NETHER_WARD))
        .total();
    assert!(zap1 > 150, "Nether Ward zaps enemy spellcaster, got {zap1}");

    // Casting a second Nether Ward replaces the first one.
    s.hero(pugna)
        .refresh()
        .cast_on(Ab::NETHER_WARD, ARENA_WEST + Vec2::from_ints(100, 0))
        .until_cast();
    assert!(
        s.view_of(pugna).unit(ward1_id).is_none(),
        "Recasting Nether Ward replaces old ward"
    );

    // Huskar (Blood Magic spends HP, not mana) is NOT zapped by Nether Ward.
    let (mut s2, [pugna2, huskar]) = ScenarioBuilder::new()
        .arena_defaults()
        .ability_draft(vec![
            DraftedKit::from_picks(
                SlotId(0),
                [Ab::NETHER_BLAST, Ab::DECREPIFY, Ab::NETHER_WARD],
                Ab::LIFE_DRAIN,
            ),
            DraftedKit::from_picks(
                SlotId(1),
                [Ab::FIREBLAST, Ab::BURNING_SPEAR, Ab::BERSERKERS_BLOOD],
                Ab::LIFE_BREAK,
            ),
        ])
        .seats([
            SeatSpec::radiant(HeroId::PUGNA)
                .at(ARENA_WEST)
                .learn(Ab::NETHER_WARD, 1),
            SeatSpec::dire(HeroId::HUSKAR)
                .at(FOE_350)
                .learn(Ab::FIREBLAST, 1),
        ])
        .build();
    s2.hero(pugna2)
        .cast_on(Ab::NETHER_WARD, ARENA_WEST + Vec2::from_ints(80, 0))
        .until_cast();
    let m_bm = s2.checkpoint();
    s2.hero(huskar).cast_on(Ab::FIREBLAST, pugna2).until_cast();
    s2.events_for(pugna2)
        .since(m_bm)
        .damaged(huskar)
        .by(Inflictor::Ability(Ab::NETHER_WARD))
        .assert_none();
}

#[test]
fn life_drain_oblivion_savant_shard_refract_ally_transfer_strong_illusion_and_reset() {
    let (mut s, [pugna, ally, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::PUGNA)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .shard()
                .item(ItemId::CLARITY)
                .item(ItemId::METEOR_HAMMER),
            SeatSpec::radiant(HeroId::CRYSTAL_MAIDEN).at(ALLY_200),
            SeatSpec::dire(HeroId::PUDGE).at(FOE_400).level(18),
        ])
        .build();
    for u in [pugna, ally, foe] {
        s.hero(u).control(u, ControlKind::Disarm, secs(30.0));
    }

    // 1. Oblivion Savant allows casting spells and non-channeled items WHILE channeling Life Drain!
    s.hero(pugna).set_pools(60, 50);
    let pugna_hp0 = s.view(pugna).hp;
    let foe_hp0 = s.view(foe).hp;
    s.hero(pugna).cast_on(Ab::LIFE_DRAIN, foe).until_cast();
    assert!(s.view(pugna).is_channeling());
    s.hero(pugna)
        .cast_on(Ab::NETHER_BLAST, FOE_400)
        .until_cast();
    s.hero(pugna)
        .use_item_on(ItemId::CLARITY, pugna)
        .until_cast();
    assert!(
        s.view(pugna).is_channeling(),
        "Oblivion Savant keeps Life Drain channeling across spell and non-channeled item use"
    );
    s.advance(secs(1.5));
    assert!(s.view(foe).hp < foe_hp0 - 300);
    assert!(s.view(pugna).hp > pugna_hp0);

    // Channeled item (Meteor Hammer) cancels Life Drain when it takes over.
    s.hero(pugna)
        .use_item_on(ItemId::METEOR_HAMMER, FOE_400)
        .until_cast();
    assert!(!s.view(foe).has_effect(Ef::PUGNA_LIFE_DRAIN));

    // 2. Shard Life Drain on own Nether Ward refracts Magical damage onto nearby enemy hero.
    s.hero(pugna).stop().refresh();
    s.hero(pugna)
        .cast_on(Ab::NETHER_WARD, ARENA_WEST + Vec2::from_ints(150, 0))
        .until_cast();
    let ward_id = s
        .view_of(pugna)
        .units()
        .find(|u| u.kind == UnitKind::WardCombat && u.team == pugna.team())
        .expect("Nether Ward")
        .id;
    let m_ref = s.checkpoint();
    s.hero(pugna).cast_on(Ab::LIFE_DRAIN, ward_id).until_cast();
    s.advance(secs(1.2));
    assert!(
        s.events_for(pugna)
            .since(m_ref)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::LIFE_DRAIN))
            .total()
            >= 100,
        "Shard Life Drain on Nether Ward must refract onto nearby enemy"
    );
    s.hero(pugna).stop();

    // 3. 7.42a Ally Life Drain: full-HP ally restores NO mana and deals NO self-damage;
    //    damaged ally heals while draining Pugna (sparing at 1 HP).
    s.hero(pugna).refresh();
    s.hero(ally).set_pools(100, 0);
    let m_full = s.checkpoint();
    s.hero(pugna).cast_on(Ab::LIFE_DRAIN, ally).until_cast();
    s.advance(secs(1.0));
    s.events_for(pugna)
        .since(m_full)
        .damaged(pugna)
        .by(Inflictor::Ability(Ab::LIFE_DRAIN))
        .assert_none();
    assert!(
        s.view(ally).mana < 15,
        "7.42a health_to_mana_rate = 0 on full-HP ally"
    );

    s.hero(ally).set_pools(40, 0);
    let ally_hp_low = s.view(ally).hp;
    s.advance(secs(0.6));
    assert!(
        s.view(ally).hp > ally_hp_low + 50,
        "Life Drain heals damaged ally"
    );

    // 4. Scepter Oblivion Savant: 2 recast charges after cooldown buffer.
    s.hero(pugna).stop().scepter().refresh();
    s.hero(pugna)
        .cast_on(Ab::NETHER_BLAST, FOE_400)
        .until_cast();
    s.advance(ms(350));
    s.hero(pugna)
        .cast_on(Ab::NETHER_BLAST, FOE_400)
        .until_cast();

    // 5. ResetHero cleans up wards/drains cleanly.
    s.hero(pugna).reset_hero();
    assert!(
        s.view_of(pugna)
            .units()
            .find(|u| u.kind == UnitKind::WardCombat && u.team == pugna.team())
            .is_none()
    );

    // 6. Strong illusions (Chaos Knight Phantasm) are drained instead of instantly destroyed.
    let (mut s2, [pugna2, ck]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::PUGNA)
                .at(ARENA_WEST)
                .level(6)
                .learn(Ab::LIFE_DRAIN, 1),
            SeatSpec::dire(HeroId::CHAOS_KNIGHT)
                .at(FOE_350)
                .level(6)
                .learn(Ab::PHANTASM, 1),
        ])
        .build();
    s2.hero(ck).cast(Ab::PHANTASM).until_cast();
    s2.advance(secs(0.7));
    let ill = s2.require_unit(ck, |u| u.is_illusion);
    s2.unit(ill).stop();
    s2.hero(ck).stop();
    s2.hero(pugna2).set_pools(50, 100);
    let p_hp0 = s2.view(pugna2).hp;
    let ill_hp0 = s2.unit_view(ill).hp;
    s2.hero(pugna2).cast_on(Ab::LIFE_DRAIN, ill).until_cast();
    s2.advance(secs(1.0));
    assert!(
        s2.try_unit_view(ill).is_some(),
        "Strong illusion is not instantly popped by Life Drain"
    );
    assert!(s2.unit_view(ill).hp < ill_hp0);
    assert!(s2.view(pugna2).hp > p_hp0 + 30);
}

#[test]
fn pugna_nether_ward_zaps_battery_assault_but_allows_pavise() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [pugna, cw, sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::PUGNA)
                .at(ARENA_WEST)
                .learn(AbilityId::NETHER_WARD, 1),
            SeatSpec::dire(HeroId::RATTLETRAP)
                .at(ARENA_WEST + Vec2::from_ints(450, 0))
                .learn(AbilityId::BATTERY_ASSAULT, 1)
                .item("item_pavise"),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(550, 150)),
        ])
        .build();
    s.hero(pugna)
        .cast_on(AbilityId::NETHER_WARD, ARENA_WEST + Vec2::from_ints(110, 0));
    s.wait_until(secs(1.0), "Nether Ward stands", |srv| {
        srv.view_of(pugna).units().any(|u| {
            u.effects
                .iter()
                .any(|e| e.id == EffectId::PUGNA_NETHER_WARD)
        })
    });
    let mark = s.checkpoint();
    s.hero(cw)
        .use_item_on("item_pavise", sven)
        .until_effect(sven, EffectId(182));
    assert_eq!(
        s.events_for(cw)
            .since(mark)
            .damaged(cw)
            .by_ability(AbilityId::NETHER_WARD)
            .count(),
        0
    );
    s.hero(cw).cast(AbilityId::BATTERY_ASSAULT);
    s.wait_until(secs(1.0), "Nether Ward zaps Clockwerk", |srv| {
        srv.events_for(cw)
            .since(mark)
            .damaged(cw)
            .by_ability(AbilityId::NETHER_WARD)
            .any()
    });
}

#[test]
fn pugna_scepter_life_drain_keeps_both_enemy_links_active() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::east;
    use bota_testkit::offset;
    use bota_testkit::secs;

    let (mut s, [pugna, axe, sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::PUGNA)
                .at(ARENA_WEST)
                .item("item_ultimate_scepter")
                .learn(AbilityId::LIFE_DRAIN, 1),
            SeatSpec::dire(HeroId::AXE).at(east(ARENA_WEST, 310)),
            SeatSpec::dire(HeroId::SVEN).at(offset(ARENA_WEST, 310, 150)),
        ])
        .build();
    let drain = Inflictor::Ability(AbilityId::LIFE_DRAIN);
    s.hero(pugna).cast_on(AbilityId::LIFE_DRAIN, axe);
    s.wait_until(secs(1.0), "first Life Drain ticks on Axe", |s| {
        s.events_for(axe).damaged(axe).by(drain).positive().any()
    });
    let mark = s.checkpoint();
    s.hero(pugna).cast_on(AbilityId::LIFE_DRAIN, sven);
    s.advance(secs(1.0));
    let axe_hits = s
        .events_for(axe)
        .since(mark)
        .damaged(axe)
        .by(drain)
        .positive()
        .count();
    let sven_hits = s
        .events_for(sven)
        .since(mark)
        .damaged(sven)
        .by(drain)
        .positive()
        .count();
    assert!(sven_hits >= 2 && axe_hits >= 2 && s.view(axe).has_effect(EffectId::PUGNA_LIFE_DRAIN));
}

#[test]
fn pugna_life_drain_does_not_instantly_destroy_enemy_illusion() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::Team;
    use bota_testkit::ARENA_EAST;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [pugna, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::PUGNA)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities(),
            SeatSpec::dire(HeroId::AXE)
                .at(ARENA_EAST)
                .level(18)
                .max_abilities()
                .item("item_manta"),
        ])
        .build();
    s.hold_and_disarm_all(&[pugna, axe], secs(15.0));

    s.hero(axe).use_item("item_manta").until_cast();
    s.advance(secs(0.35));
    let ill_pos = s
        .view_of(axe)
        .units()
        .find(|u| u.team == Team::Dire && u.has_effect(EffectId::ILLUSION))
        .expect("Dire Axe Manta illusion")
        .pos;
    let ill_id = s
        .view_of(pugna)
        .units()
        .find(|u| {
            u.team == Team::Dire
                && u.hero == Some(HeroId::AXE)
                && u.pos.within(ill_pos, Fixed::from_int(10))
        })
        .expect("Dire Axe Manta illusion visible to Pugna")
        .id;
    let ill = s.unit_handle(pugna, ill_id);
    let hp_before = s.unit_view(ill).hp;

    s.hero(pugna)
        .cast_on(AbilityId::LIFE_DRAIN, ill)
        .until_cast();
    s.advance(secs(1.2));
    let hp_after = s.try_unit_view(ill).map(|u| u.hp);
    assert!(
        hp_after.is_some_and(|hp| hp > 0 && hp < hp_before),
        "Life Drain must damage illusion normally without instant-killing (before={hp_before}, after={hp_after:?})"
    );
}

#[test]
fn pugna_oblivion_savant_allows_blink_during_town_portal_scroll_without_cancelling_tp() {
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_proto::ItemSlot;
    use bota_proto::Order;
    use bota_proto::Target;
    use bota_proto::Team;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_EAST;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [pugna, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::PUGNA)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .item(ItemId::BLINK_DAGGER),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
        ])
        .build();
    s.hold_and_disarm_all(&[pugna, axe], secs(15.0));
    s.hero(pugna).refresh();

    let tower = s.nearest_tower(pugna, Team::Radiant, ARENA_WEST);
    let tower_pos = s.unit_view(tower).pos;
    s.hero(pugna).order(Order::Use {
        slot: ItemSlot::TOWN_PORTAL,
        target: Target::Pos(tower_pos),
    });
    s.advance(secs(0.35));
    assert!(!s.view_of(pugna).teleports.is_empty());

    s.hero(pugna)
        .use_item_on(ItemId::BLINK_DAGGER, ARENA_WEST + Vec2::from_ints(0, 400))
        .until_cast();
    s.advance(ms(170));
    assert!(
        !s.view_of(pugna).teleports.is_empty(),
        "Oblivion Savant must let Pugna Blink during TP without cancelling TP"
    );
}

#[test]
fn pugna_decrepify_on_debuff_immune_ally_does_not_disarm_them() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::StatusFlags;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [pugna, axe, sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::PUGNA)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities(),
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA_WEST + Vec2::from_ints(150, 0))
                .level(18)
                .item("item_black_king_bar"),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(2000, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[pugna, sven], secs(15.0));
    s.hero(axe).hold();

    s.hero(axe).use_item("item_black_king_bar").until_cast();
    s.wait_for_status(axe, StatusFlags::MAGIC_IMMUNE, secs(0.5));
    s.hero(pugna)
        .cast_on(AbilityId::DECREPIFY, axe)
        .until_cast();
    s.advance(secs(0.35));
    assert!(!s.view(axe).has_status(StatusFlags::ETHEREAL));
    assert!(!s.view(axe).is_disarmed());
}

/// H3-014 (M6): `pugna_nether_ward` deals zap damage BEFORE the enemy spell takes effect; if the
/// zap kills the caster, the spell does not fire.
#[test]
fn pugna_nether_ward_kills_caster_before_spell_effect_fires() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::RulePreset;
    use bota_proto::Vec2;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::secs;
    const RIVER: Vec2 = Vec2::from_ints(8700, 8800);

    let (mut s, [pugna, sven, lina]) = TestServer::arena([
        Seat::rad(HeroId::PUGNA).at(RIVER).level(19).max_abilities(),
        Seat::rad(HeroId::SVEN)
            .at(RIVER + Vec2::from_ints(500, 0))
            .level(19),
        Seat::dire(HeroId::LINA)
            .at(RIVER + Vec2::from_ints(950, 0))
            .level(19)
            .max_abilities(),
    ])
    .preset(RulePreset::SoloMid)
    .seed(21)
    .passive()
    .build();

    s.hero(pugna)
        .cast_on(AbilityId::NETHER_WARD, RIVER + Vec2::from_ints(200, 0))
        .until_cast();
    // Drop Lina to 5% HP (~70 HP): guaranteed fatal to lvl 4 Nether Ward zap on Laguna Blade.
    s.hero(lina).set_pools(5, 100);
    let ally_hp_before = s.view(sven).hp;

    let log = s.measure(pugna, |s| {
        s.hero(lina)
            .cast_on(AbilityId::LAGUNA_BLADE, sven)
            .until_death_of(lina);
        s.advance(secs(0.5));
    });
    log.damaged(lina)
        .by_ability(AbilityId::NETHER_WARD)
        .positive()
        .assert_any();
    assert!(
        !s.is_alive(lina),
        "precondition: Nether Ward zap must kill Lina"
    );
    assert_eq!(
        s.view(sven).hp,
        ally_hp_before,
        "Dota 7.42a: Lethal Nether Ward zap must prevent Laguna Blade from damaging ally"
    );
}

/// H3-017 (M8): Allied `pugna_decrepify` amplifies BOTH incoming and OUTGOING heals (+25% at lvl 4).
#[test]
fn pugna_decrepify_amplifies_ally_outgoing_heal() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::RulePreset;
    use bota_proto::Vec2;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::item;
    const RIVER: Vec2 = Vec2::from_ints(8700, 8800);

    let (mut s, [pugna, lion, axe, _sven]) = TestServer::arena([
        Seat::rad(HeroId::PUGNA).at(RIVER).level(15).max_abilities(),
        Seat::rad(HeroId::LION)
            .at(RIVER + Vec2::from_ints(150, 0))
            .level(15)
            .max_abilities()
            .item("item_mekansm"),
        Seat::rad(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(300, 0))
            .level(15)
            .pools(20, 100),
        Seat::dire(HeroId::SVEN)
            .at(RIVER + Vec2::from_ints(1500, 0))
            .level(15),
    ])
    .preset(RulePreset::SoloMid)
    .seed(29)
    .build();

    s.hero(pugna)
        .cast_on(AbilityId::DECREPIFY, lion)
        .until_cast();
    let healed = s
        .measure(axe, |s| {
            s.hero(lion).use_item("item_mekansm").until_cast();
        })
        .heals()
        .on(axe)
        .by(item("item_mekansm"))
        .amounts();
    // Decrepify adds 25% outgoing healing to Mekansm's 250. Heals report by truncation.
    assert_eq!(healed, [312]);
}

/// H3-016 (M12): `pugna_life_drain` has `health_to_mana_rate = 0` in 7.42a: draining a full-HP
/// low-mana ally neither restores ally mana nor deals self-damage to Pugna.
#[test]
fn pugna_life_drain_on_full_hp_ally_does_not_restore_mana_or_self_damage() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::RulePreset;
    use bota_proto::Vec2;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::secs;
    const RIVER: Vec2 = Vec2::from_ints(8700, 8800);

    let (mut s, [pugna, axe, _sven]) = TestServer::arena([
        Seat::rad(HeroId::PUGNA).at(RIVER).level(19).max_abilities(),
        Seat::rad(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(200, 0))
            .level(19)
            .pools(100, 0),
        Seat::dire(HeroId::SVEN)
            .at(RIVER + Vec2::from_ints(1500, 0))
            .level(15),
    ])
    .preset(RulePreset::SoloMid)
    .seed(39)
    .build();

    let pugna_hp_before = s.view(pugna).hp;
    let ally_mana_before = s.view(axe).mana;
    s.hero(pugna)
        .cast_on(AbilityId::LIFE_DRAIN, axe)
        .until_cast();
    s.advance(secs(1.5));

    let self_dmg = pugna_hp_before - s.view(pugna).hp;
    let mana_gained = s.view(axe).mana - ally_mana_before;
    assert!(
        self_dmg <= 0 && mana_gained <= 15,
        "Dota 7.42a: Life Drain (health_to_mana_rate=0) on a full-HP ally must NOT damage Pugna or restore mana (self_dmg={self_dmg}, mana_gained={mana_gained})"
    );
}
