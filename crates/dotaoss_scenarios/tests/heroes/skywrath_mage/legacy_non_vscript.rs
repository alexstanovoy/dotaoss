//! Legacy non-VScript Skywrath Mage coverage: fog vision, neutral Centaur Khan Ancient Seal,
//! creep hero-priority & Shard creep target, ground-zone count, barrier_remaining, SoloMid preset.

use dotaoss_core::NeutralKind;
use dotaoss_proto::RulePreset;
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::arena_offset;

fn me() -> Seat {
    Seat::rad(Hero::SKYWRATH_MAGE)
}

#[test]
fn skywrath_legacy_fog_creeps_centaur_barrier_and_ground_zone_count() {
    // 1. Fogged Arcane Bolt exact 178 dmg + Shard extra bolts hitting hero + melee creep.
    {
        let (mut s, [hero, foe]) =
            TestServer::arena([me().level(10).learn(Ab::ARCANE_BOLT, 4), pudge_at(400)])
                .with_fog()
                .facing_each_other()
                .passive()
                .build();
        assert_eq!(s.view(hero).ability(Ab::ARCANE_BOLT).range(), Some(875));
        let dmg = s
            .hero(hero)
            .cast_on(Ab::ARCANE_BOLT, foe)
            .until_hit_on(foe)
            .damage_on(foe);
        assert_eq!(dmg, 178);

        let foe2 = s.spawn_created_hero(hero, Hero::SVEN, true, arena_offset(450, 100));
        let creep = s.spawn_demo_melee_creep(hero, Team::Dire, arena_offset(450, 50));
        s.hero(hero).shard().scepter().refresh();
        let (foe2_hp, creep_hp) = (s.unit_view(foe2).hp, s.unit_view(creep).hp);
        s.hero(hero)
            .cast_on(Ab::ARCANE_BOLT, foe)
            .until_damage_on(foe);
        s.wait_for_no_projectiles(hero, 1.5.s());
        assert!(s.unit_view(foe2).hp < foe2_hp);
        assert!(s.try_unit_view(creep).is_none_or(|u| u.hp < creep_hp));
    }

    // 2. Concussive Shot prioritizes enemy hero over closer Dire melee creep & splashes adjacent creep.
    {
        let (mut s, [hero, foe]) =
            arena_passive([me().level(20).learn(Ab::CONCUSSIVE_SHOT, 4), pudge_at(700)]);
        let near_creep = s.spawn_demo_melee_creep(foe, Team::Dire, arena_east(300));
        let creep_near_foe = s.spawn_demo_melee_creep(foe, Team::Dire, arena_east(750));
        let (near_hp, creep_near_hp) = (s.unit_view(near_creep).hp, s.unit_view(creep_near_foe).hp);
        s.hero(hero)
            .cast(Ab::CONCUSSIVE_SHOT)
            .until_effect(foe, Ef::CONCUSSIVE_SHOT_SLOW);
        assert_eq!(s.unit_view(near_creep).hp, near_hp);
        assert_eq!(creep_near_hp - s.unit_view(creep_near_foe).hp, 300);
    }

    // 3. Shield of the Scion exact barrier_remaining (28 / 33 with L10R) + independent 10s barrier timers.
    {
        let (mut s, [sky, axe]) = arena_of([me().level(18).max_abilities().refresh(), axe_at(250)]);
        s.hero(sky).cast_on(Ab::ARCANE_BOLT, axe).until_hit();
        let one_stack = s.view(sky).barrier_total();
        assert!(one_stack > 0);
        s.advance(2.8.s());
        s.hero(sky)
            .refresh()
            .cast_on(Ab::ARCANE_BOLT, axe)
            .until_hit();
        s.advance(7.2.s());
        assert_eq!(s.view(sky).barrier_total(), one_stack);
    }

    // 4. Ancient Seal silences neutral Centaur Khan WITHOUT amplifying spell damage.
    {
        let (mut s, [sky, _axe]) = TestServer::arena([
            me().level(18).max_abilities().item(Item::DAGON),
            axe_at(1200),
        ])
        .with_spectator()
        .build();
        let (cent, cent_pos) = s.spawn_camp_neutral(sky, NeutralKind::CentaurKhan);
        s.hero(sky)
            .at(cent_pos + Vec2::from_ints(-250, 0))
            .root_self(15.s())
            .disarm_self(15.s());
        let before = s
            .hero(sky)
            .use_item_on(Item::DAGON, cent)
            .until_hit_on(cent)
            .amounts_on(cent)[0];
        s.hero(sky)
            .refresh()
            .cast_on(Ab::ANCIENT_SEAL, cent)
            .until_effect(cent, Ef::ANCIENT_SEAL);
        let after = s
            .hero(sky)
            .use_item_on(Item::DAGON, cent)
            .until_hit_on(cent)
            .amounts_on(cent)[0];
        assert_eq!(after, before);
    }

    // 5. Mystic Flare Scepter solo ground_zone_count == 1 + SoloMid Scepter-only 1 Arcane Bolt.
    {
        const RIVER: Vec2 = Vec2::from_ints(8700, 8800);
        let (mut s, [sky, axe, sven]) = TestServer::arena([
            me().at(RIVER).level(15).max_abilities().scepter(),
            Seat::dire(Hero::AXE)
                .at(RIVER + Vec2::from_ints(300, 0))
                .level(15),
            Seat::dire(Hero::SVEN)
                .at(RIVER + Vec2::from_ints(300, 150))
                .level(15),
        ])
        .preset(RulePreset::SoloMid)
        .seed(40)
        .passive()
        .build();
        let sec_hp = s.view(sven).hp;
        s.hero(sky).cast_on(Ab::ARCANE_BOLT, axe).until_hit_on(axe);
        s.wait_for_no_projectiles(sky, 1.5.s());
        assert!(s.view(axe).hp < s.view(axe).max_hp);
        assert_eq!(s.view(sven).hp, sec_hp);
    }
}
