//! Shadow Shaman (`npc_dota_hero_shadow_shaman`) Dota 7.42 behavioral E2E tests.

use bota_core::{NeutralKind, QUARTERS_A_PIP};
use bota_proto::{
    AbilityId as Ab, DamageKind, EffectId as Ef, HeroId, ItemId, StatusFlags, Team, UnitKind,
    UnitView, Vec2,
};
use bota_testkit::{ARENA_WEST, Seat, ms, secs};

use super::{
    HOME, PUDGE_DRAFT, arena, assert_no_dmg_by, dmg_amounts_by, draft_arena, home_at, home_dx,
    passive_arena, pt,
};

fn ss() -> Seat {
    Seat::rad(HeroId::SHADOW_SHAMAN).at(HOME)
}

fn pudge(dx: i32) -> Seat {
    Seat::dire(HeroId::PUDGE).at(home_dx(dx))
}

fn is_rad_ward(u: &UnitView) -> bool {
    u.team == Team::Radiant && u.kind == UnitKind::WardCombat
}

#[test]
fn ether_shock_cone_multi_target_bkb_linkens_and_l25_talent() {
    let (mut s, [ss, foe]) = passive_arena([
        ss().level(25).learn(Ab::ETHER_SHOCK, 4),
        pudge(400).level(1).item("item_black_king_bar"),
    ]);
    let c_front = s.spawn_demo_neutral_at(ss, NeutralKind::CentaurKhan, home_at(450, 60));
    let c_back = s.spawn_demo_neutral_at(ss, NeutralKind::CentaurKhan, home_dx(-300));
    s.hero(ss)
        .stun(c_front, secs(20.0))
        .stun(c_back, secs(20.0));

    let m0 = s.checkpoint();
    s.hero(ss).cast_on(Ab::ETHER_SHOCK, foe).until_cast();
    s.advance(ms(150));
    assert_eq!(
        s.events_for(foe)
            .since(m0)
            .damaged(foe)
            .by(Ab::ETHER_SHOCK)
            .amounts(),
        [234]
    );
    assert_eq!(
        s.events_for(ss)
            .since(m0)
            .damaged_unit(c_front.id())
            .by(Ab::ETHER_SHOCK)
            .total(),
        320
    );
    s.events_for(ss)
        .since(m0)
        .damaged_unit(c_back.id())
        .by(Ab::ETHER_SHOCK)
        .assert_none();

    // 7.42 BKB: casting on creep hits BKB'd secondary hero in cone for 94 mitigated magical damage.
    s.hero(ss).refresh_hero(true, true);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    assert_eq!(
        dmg_amounts_by(&mut s, foe, foe, Ab::ETHER_SHOCK, |s| {
            s.hero(ss).cast_on(Ab::ETHER_SHOCK, c_front).until_cast();
            s.advance(ms(150));
        }),
        [94]
    );

    // L25R +250 Ether Shock deals 417 through 27% MR; Linken's blocks primary cast.
    s.advance(secs(9.2));
    s.hero(foe).set_pools(100, 100);
    s.hero(ss)
        .talent("special_bonus_unique_shadow_shaman_3")
        .refresh_hero(true, true);
    assert_eq!(
        dmg_amounts_by(&mut s, foe, foe, Ab::ETHER_SHOCK, |s| {
            s.hero(ss).cast_on(Ab::ETHER_SHOCK, foe).until_cast();
            s.advance(ms(150));
        }),
        [417]
    );

    s.hero(foe).item(ItemId::LINKENS_SPHERE).set_pools(100, 100);
    let hp_blk = s.view(foe).hp;
    s.hero(ss)
        .refresh_hero(true, true)
        .cast_on(Ab::ETHER_SHOCK, foe)
        .until_cast();
    s.advance(ms(150));
    assert_eq!(s.view(foe).hp, hp_blk);
}

#[test]
fn hex_disables_strong_dispellable_l15_break_and_destroys_illusions() {
    let dry = pt(9000, 9000);
    let (mut s, [ss, foe, abaddon]) = passive_arena([
        Seat::rad(HeroId::SHADOW_SHAMAN)
            .at(dry)
            .level(15)
            .learn(Ab::SHADOW_SHAMAN_VOODOO, 4),
        Seat::dire(HeroId::PUDGE)
            .at(dry + pt(350, 0))
            .level(15)
            .item(ItemId::LOTUS_ORB),
        Seat::dire(HeroId::ABADDON)
            .at(dry + pt(450, 0))
            .level(6)
            .learn(Ab::APHOTIC_SHIELD, 1)
            .item(ItemId::LOTUS_ORB),
    ]);

    s.hero(ss)
        .cast_on(Ab::SHADOW_SHAMAN_VOODOO, foe)
        .until_cast();
    s.expect_status(
        foe,
        StatusFlags::HEXED | StatusFlags::SILENCED | StatusFlags::DISARMED,
    );
    s.expect_no_status(foe, StatusFlags::BROKEN);
    assert_eq!(s.view(foe).move_speed.to_int(), 100);

    // Basic dispel (Lotus) keeps Hex; Strong dispel (Aphotic Shield) removes Hex.
    s.hero(abaddon)
        .use_item_on(ItemId::LOTUS_ORB, foe)
        .until_cast();
    s.advance(ms(50));
    s.expect_status(foe, StatusFlags::HEXED);
    s.hero(abaddon)
        .cast_on(Ab::APHOTIC_SHIELD, foe)
        .until_cast();
    s.advance(ms(50));
    s.expect_no_status(foe, StatusFlags::HEXED);

    // L15L talent adds Break (survives basic dispel, removed by strong dispel).
    s.hero(ss)
        .talent("special_bonus_unique_shadow_shaman_7")
        .refresh_hero(true, true)
        .cast_on(Ab::SHADOW_SHAMAN_VOODOO, foe)
        .until_cast();
    s.hero(abaddon).refresh_hero(true, true);
    s.expect_status(foe, StatusFlags::BROKEN);
    s.hero(abaddon)
        .use_item_on(ItemId::LOTUS_ORB, foe)
        .until_cast();
    s.advance(ms(50));
    s.expect_status(foe, StatusFlags::BROKEN);
    s.hero(abaddon)
        .cast_on(Ab::APHOTIC_SHIELD, foe)
        .until_cast();
    s.advance(ms(50));
    s.expect_no_status(foe, StatusFlags::BROKEN);

    // Let Lotus Echo Shell expire, then verify Hex instantly destroys enemy illusions.
    s.advance(secs(6.5));
    s.hero(foe).item(ItemId::MANTA);
    let ills = s.spawn_manta_illusions(foe);
    assert_eq!(ills.len(), 2);
    s.hero(ss).refresh_hero(true, true);
    let _ = s.hero(ss).cast_on(Ab::SHADOW_SHAMAN_VOODOO, ills[0]);
    s.wait_until(secs(1.5), "Hex instantly destroys enemy illusion", |s| {
        s.illusions_of(foe).len() < 2
    });
}

#[test]
fn shackles_channel_self_heal_and_scepter_ether_shock() {
    let (mut s, [ss, foe]) = passive_arena([
        ss().level(20)
            .skills(&[(Ab::ETHER_SHOCK, 4), (Ab::SHACKLES, 4)])
            .pools(45, 100),
        pudge(350).level(20),
    ]);
    assert_eq!(s.view(ss).ability(Ab::SHACKLES).range, Some(450));

    let (ss_hp0, foe_hp0) = (s.view(ss).hp, s.view(foe).hp);
    s.hero(ss).cast_on(Ab::SHACKLES, foe).until_cast();
    s.advance(secs(1.0));
    assert!(s.view(foe).is_stunned() && s.view(foe).hp < foe_hp0 && s.view(ss).hp > ss_hp0);
    s.hero(ss).stop();

    // Scepter raises cast range 450 -> 600 and fires full 320 Ether Shock at nearby creep every 0.9s.
    s.hero(ss).scepter().refresh_hero(true, true);
    s.hero(foe).at(home_dx(580)).stop();
    s.advance(ms(50));
    let near = s.spawn_demo_neutral_at(ss, NeutralKind::CentaurKhan, s.view(foe).pos + pt(120, 0));
    s.hero(ss).stun(near, secs(10.0));
    let shock_dmg = s
        .measure(ss, |s| {
            s.hero(ss).cast_on(Ab::SHACKLES, foe).until_cast();
            assert_eq!(s.view(ss).pos, HOME);
            s.advance(secs(1.4));
        })
        .damaged_unit(near.id())
        .by(Ab::ETHER_SHOCK)
        .total();
    assert_eq!(shock_dmg, 320);
}

#[test]
fn shackles_full_channel_beats_and_l20_duration_talent() {
    let (mut s, [ss, _]) = arena([
        ss().level(15).learn(Ab::SHACKLES, 4).disarmed(),
        pudge(1500),
    ]);
    let creep = s.spawn_demo_neutral_at(ss, NeutralKind::CentaurKhan, home_dx(200));
    s.hero(ss).stun(creep, secs(10.0));
    let beats = s
        .measure(ss, |s| {
            s.hero(ss).cast_on(Ab::SHACKLES, creep).until_cast();
            s.wait_for_channel_end(ss, secs(6.0));
        })
        .damaged_unit(creep.id())
        .by(Ab::SHACKLES)
        .amounts();
    assert_eq!(beats.len(), 42);
    assert!(beats.iter().all(|&x| x == 7));

    // L20R +1.5s Shackles talent keeps channeling past base 4.2s (>4.5s).
    s.hero(ss)
        .level(20)
        .talent("special_bonus_unique_shadow_shaman_2")
        .refresh_hero(true, true);
    let creep2 = s.spawn_demo_neutral_at(ss, NeutralKind::CentaurKhan, home_at(200, 120));
    s.hero(ss)
        .stun(creep2, secs(10.0))
        .cast_on(Ab::SHACKLES, creep2)
        .until_cast();
    s.advance(secs(4.5));
    assert!(s.view(ss).is_channeling());
}

#[test]
fn fowl_play_innate_prevents_lethal_spawns_two_chickens_respects_break_and_resets_on_respawn() {
    let (mut s, [ss, foe]) = passive_arena([
        ss().level(6).pools(10, 100),
        Seat::dire(HeroId::LION)
            .at(home_dx(350))
            .level(6)
            .learn(Ab::FINGER_OF_DEATH, 1),
    ]);
    s.hero(foe)
        .stun(ss, secs(5.0))
        .cast_on(Ab::FINGER_OF_DEATH, ss)
        .until_cast();
    s.advance(ms(400));
    assert!(s.is_alive(ss) && s.view(ss).hp == 1 && !s.view(ss).is_stunned());
    s.expect_status(ss, StatusFlags::HEXED);
    s.expect_effect(ss, Ef::FOWL_PLAY_DAMAGE_REDUCTION);
    let chickens = s.illusions_of(ss);
    assert_eq!(chickens.len(), 2);
    assert!(
        chickens
            .iter()
            .all(|&c| s.unit_view(c).has_status(StatusFlags::HEXED))
    );
    let fp_cd = s.view(ss).ability_cooldown_remaining(Ab::FOWL_PLAY);
    assert!(fp_cd >= secs(118.0) && fp_cd <= secs(120.0));

    s.advance(secs(3.2));
    assert!(s.illusions_of(ss).is_empty());

    s.hero(foe)
        .refresh_hero(true, true)
        .cast_on(Ab::FINGER_OF_DEATH, ss)
        .until_cast();
    s.wait_until(secs(1.0), "lethal kills while Fowl Play on CD", |s| {
        !s.is_alive(ss)
    });
    s.hero(ss).respawn();
    s.advance(ms(100));
    assert_eq!(s.view(ss).ability_cooldown_remaining(Ab::FOWL_PLAY), ms(0));

    // Break disables Fowl Play -> lethal kills outright.
    s.hero(ss).at(HOME).set_pools(25, 100);
    s.hero(foe).refresh_hero(true, true);
    s.apply_pure_break(ss);
    s.hero(foe).cast_on(Ab::FINGER_OF_DEATH, ss).until_cast();
    s.wait_until(secs(1.0), "Break disables Fowl Play", |s| !s.is_alive(ss));
}

#[test]
fn mass_serpent_ward_ring_geometry_and_facing() {
    for (dx, dy) in [(300, 0), (0, 300), (-300, 0), (0, -300)] {
        let toward = pt(dx, dy);
        let (mut s, [ss, _]) = arena([ss().level(6).learn(Ab::MASS_SERPENT_WARD, 1), pudge(1500)]);
        let aim = HOME + toward;
        s.hero(ss).cast_on(Ab::MASS_SERPENT_WARD, aim).until_cast();
        s.advance(ms(100));
        let caster_facing = s.view(ss).facing.brads;
        let wards: Vec<_> = s.view_of(ss).units().filter(|u| is_rad_ward(u)).collect();
        assert_eq!(wards.len(), 10);
        let dir = bota_core::facing_towards(Vec2::ZERO, toward).brads;
        for w in &wards {
            let ang = bota_core::facing_towards(aim, w.pos).brads;
            let off = i32::from(ang.wrapping_sub(dir)) % 6554;
            assert!(off <= 8 || 6554 - off <= 8, "off={off}");
            assert_eq!(w.facing.brads, caster_facing);
        }
    }
}

#[test]
fn mass_serpent_ward_synchronized_volleys() {
    let (mut s, [ss, foe]) = passive_arena([
        ss().level(6).learn(Ab::MASS_SERPENT_WARD, 1),
        Seat::dire(HeroId::PUDGE).at(home_at(221, 36)).level(25),
    ]);
    let aim = s.view(foe).pos;
    let m = s.checkpoint();
    s.hero(ss).cast_on(Ab::MASS_SERPENT_WARD, aim).until_cast();
    s.advance(secs(0.8));
    assert_eq!(s.events_for(foe).since(m).damaged(foe).count(), 10);
    s.advance(secs(1.6));
    assert_eq!(s.events_for(foe).since(m).damaged(foe).count(), 20);
}

#[test]
fn mass_serpent_ward_l3_stats_cap_talents_split_shot_and_reset() {
    let (mut s, [ss, foe]) = passive_arena([
        ss().level(25).learn(Ab::MASS_SERPENT_WARD, 3).shard(),
        pudge(0).level(20),
    ]);
    let tower = s.nearest_tower(ss, Team::Dire, HOME);
    let tpos = s.unit_view(tower).pos;
    s.hero(ss).at(tpos + pt(-350, 0)).invulnerable(true);
    s.hero(foe).at(tpos + pt(-180, 120));
    s.advance(ms(100));
    let aim = s.view(foe).pos;
    s.hero(ss).cast_on(Ab::MASS_SERPENT_WARD, aim).until_cast();
    s.advance(ms(100));
    let w0 = s.unit_view(s.require_unit(ss, is_rad_ward));
    assert_eq!((w0.attack_damage, w0.max_hp), (120, 2 * QUARTERS_A_PIP));

    s.hero(ss)
        .talent("special_bonus_unique_shadow_shaman_8")
        .talent("special_bonus_unique_shadow_shaman_1")
        .talent("special_bonus_unique_shadow_shaman_4");
    for _ in 0..2 {
        s.hero(ss)
            .refresh_hero(true, true)
            .cast_on(Ab::MASS_SERPENT_WARD, aim)
            .until_cast();
        s.advance(ms(100));
    }
    let wards: Vec<_> = s.view_of(ss).units().filter(|u| is_rad_ward(u)).collect();
    assert!(wards.len() <= 24);
    let up = wards
        .iter()
        .find(|w| w.max_hp == 3 * QUARTERS_A_PIP)
        .expect("L20L 3-pip ward");
    assert_eq!(up.attack_range.to_int(), 810);
    let tower_hp0 = s.unit_view(tower).hp;
    s.advance(secs(1.5));
    assert!(s.unit_view(tower).hp < tower_hp0);

    s.hero(ss).reset_hero();
    s.advance(ms(100));
    assert!(s.find_units(ss, is_rad_ward).is_empty());
}

#[test]
fn urnaconda_shard_aoe_damage_and_mega_serpent_ward() {
    let (mut s, [ss, foe]) = passive_arena([
        ss().level(12).learn(Ab::MASS_SERPENT_WARD, 2).shard(),
        pudge(350).level(1),
    ]);
    let fpos = s.view(foe).pos;
    assert_eq!(
        dmg_amounts_by(&mut s, foe, foe, Ab::URNACONDA, |s| {
            s.hero(ss).cast_on(Ab::URNACONDA, fpos).until_cast();
            s.advance(secs(1.0));
        }),
        [201]
    );
    let mega = s.find_units(ss, is_rad_ward);
    assert_eq!(mega.len(), 1);
    let m = s.unit_view(mega[0]);
    assert_eq!((m.attack_damage, m.max_hp), (340, 8 * QUARTERS_A_PIP));
}

#[test]
fn ether_shock_works_in_ability_draft() {
    let (mut s, [sven, foe]) = draft_arena(
        [
            (
                [Ab::ETHER_SHOCK, Ab::SHADOW_SHAMAN_VOODOO, Ab::SHACKLES],
                Ab::MASS_SERPENT_WARD,
            ),
            PUDGE_DRAFT,
        ],
        [
            Seat::rad(HeroId::SVEN)
                .at(HOME)
                .level(7)
                .learn(Ab::ETHER_SHOCK, 4),
            pudge(350).level(1),
        ],
    );
    assert_eq!(
        dmg_amounts_by(&mut s, foe, foe, Ab::ETHER_SHOCK, |s| {
            s.hero(sven).cast_on(Ab::ETHER_SHOCK, foe).until_cast();
            s.advance(ms(150));
        }),
        [234]
    );
}

#[test]
fn shadow_shaman_scepter_shackles_radiates_ether_shock() {
    let (mut s, [ss, axe, pudge, lina]) = arena([
        Seat::rad(HeroId::SHADOW_SHAMAN)
            .level(7)
            .skills(&[(Ab::ETHER_SHOCK, 4), (Ab::SHACKLES, 4)])
            .scepter(),
        Seat::dire(HeroId::AXE).east(300),
        Seat::dire(HeroId::PUDGE).offset(300, 480),
        Seat::dire(HeroId::LINA).offset(300, -480),
    ]);
    let log = s.measure(ss, |s| {
        s.hero(ss).cast_on(Ab::SHACKLES, axe).until_cast();
        s.advance(secs(1.9));
    });
    log.damaged(pudge).by(Ab::ETHER_SHOCK).assert_any();
    log.damaged(lina).by(Ab::ETHER_SHOCK).assert_any();
}

#[test]
fn shadow_shaman_fowl_play_dies_to_reapers_scythe() {
    let (mut s, [ss, necro]) = arena([
        Seat::rad(HeroId::SHADOW_SHAMAN).pools(20, 100),
        Seat::dire(HeroId::NECROPHOS)
            .east(350)
            .level(6)
            .learn(Ab::REAPERS_SCYTHE, 1),
    ]);
    s.hero(necro).cast_on(Ab::REAPERS_SCYTHE, ss).until_cast();
    s.advance(secs(2.6));
    assert!(s.player(ss).respawn_left > 0);
}

#[test]
fn shadow_shaman_fowl_play_disjoints_incoming_projectiles() {
    let (mut s, [ss, wk]) = passive_arena([
        Seat::rad(HeroId::SHADOW_SHAMAN),
        Seat::dire(HeroId::WRAITH_KING)
            .east(500)
            .learn(Ab::WRAITHFIRE_BLAST, 1),
    ]);
    s.hero(ss).at(ARENA_WEST).root_self(secs(10.0));
    s.hero(wk).root_self(secs(10.0));
    s.hero(wk)
        .cast_on(Ab::WRAITHFIRE_BLAST, ss)
        .until_launched();
    s.hero(ss).damage(1000, DamageKind::Pure);
    s.wait_effect(ss, Ef::FOWL_PLAY_CHICKEN);
    s.advance(secs(1.0));
    s.expect_no_effect(ss, Ef::WRAITHFIRE_BLAST_DOT);
}

#[test]
fn shadow_shaman_scepter_shackles_on_ally_does_not_stun_or_damage_ally() {
    let (mut s, [ss, axe, _]) = passive_arena([
        Seat::rad(HeroId::SHADOW_SHAMAN)
            .level(18)
            .max_abilities()
            .scepter(),
        Seat::rad(HeroId::AXE).east(150).level(18),
        Seat::dire(HeroId::SVEN).east(2000),
    ]);
    s.advance(secs(2.5));
    let hp_before = s.view(axe).hp;
    s.hero(ss).cast_on(Ab::SHACKLES, axe).until_cast();
    s.advance(secs(1.0));
    s.expect_effect(axe, Ef::SHADOW_SHAMAN_SHACKLES);
    assert!(!s.view(axe).is_stunned() && s.view(axe).hp >= hp_before);
}

#[test]
fn shadow_shaman_scepter_shackles_ether_shock_does_not_damage_the_shackled_enemy() {
    let (mut s, [ss, axe]) = passive_arena([
        Seat::rad(HeroId::SHADOW_SHAMAN)
            .level(18)
            .max_abilities()
            .scepter(),
        Seat::dire(HeroId::AXE).east(150).level(18),
    ]);
    assert_no_dmg_by(&mut s, ss, axe, Ab::ETHER_SHOCK, |s| {
        s.hero(ss).cast_on(Ab::SHACKLES, axe).until_cast();
        s.advance(secs(1.5));
    });
}
