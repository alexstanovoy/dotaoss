//! Non-VScript legacy coverage for Dawnbreaker: daytime clock progression (`start_game` /
//! `set_game_time`) with `vision_radius` sunrise-noon-dusk decay, `ground_zones` inspection on
//! automatic Hammer return, fire-trail pulse timestamp spacing, `is_out_of_game` / `channel` /
//! `learnable` wire views, and `reset_hero` teardown.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::{duel, vs_pudge};
use dotaoss_testkit::{DurationExt, Seat, TestServer, arena_east, arena_offset, dist_units, east};

#[test]
fn dawnbreaker_legacy_clock_decay_ground_zones_self_stun_and_wire_views() {
    // 1. Break of Dawn sunrise / noon / dusk vision_radius & damage decay + Break + reset_hero.
    {
        let (mut s, [d, _]) = vs_pudge(HeroId::DAWNBREAKER, 400, 10, &[]);
        s.advance(100.ms());
        s.expect_no_effect(d, Ef::BREAK_OF_DAWN);

        s.start_game();
        s.advance(150.ms());
        s.expect_effect(d, Ef::BREAK_OF_DAWN);
        assert_eq!(
            (
                s.view(d).vision_radius().map(|v| v.to_int()),
                s.view(d).attack_damage_min
            ),
            (Some(2070), 100)
        );

        s.set_game_time(150);
        s.advance(150.ms());
        assert_eq!(s.view(d).vision_radius().map(|v| v.to_int()), Some(1935));
        assert_eq!(s.view(d).attack_damage_min, 85 + 85 * 9 / 100);

        s.set_game_time(298);
        s.advance(150.ms());
        assert_eq!(
            s.view(d).vision_radius().unwrap().to_int(),
            1800 + (270 * 2 + 150) / 300
        );

        s.set_game_time(601);
        s.advance(150.ms());
        assert_eq!(s.view(d).attack_damage_min, 100);
        s.apply_silver_edge_break(d);
        s.advance(150.ms());
        s.expect_no_effect(d, Ef::BREAK_OF_DAWN);
        assert_eq!(s.view(d).attack_damage_min, 85);
    }

    // 2. Sub-abilities Converge/Land are non-learnable; non-Shard Starbreaker self-stun recovery blocks walk.
    {
        let (mut s, [d, _]) = duel(
            HeroId::DAWNBREAKER,
            HeroId::AXE,
            500,
            10,
            &[
                (Ab::STARBREAKER, 1),
                (Ab::CELESTIAL_HAMMER, 1),
                (Ab::SOLAR_GUARDIAN, 1),
            ],
        );
        assert!(
            s.view(d)
                .try_ability(Ab::CONVERGE)
                .is_none_or(|a| a.learnable() == Some(false))
        );
        assert!(
            s.view(d)
                .try_ability(Ab::DAWNBREAKER_LAND)
                .is_none_or(|a| a.learnable() == Some(false))
        );
        s.hero(d)
            .cast_on(Ab::STARBREAKER, arena_east(200))
            .until_effect(d, Ef::STARBREAKER_CASTER);
        s.wait_effect_end(d, Ef::STARBREAKER_CASTER);
        let p0 = s.view(d).pos;
        s.hero(d).move_to(east(p0, 600));
        s.advance(130.ms());
        assert_eq!(dist_units(p0, s.view(d).pos), 0);
        s.advance(200.ms());
        s.hero(d).move_to(east(p0, 600));
        s.advance(200.ms());
        assert!(dist_units(p0, s.view(d).pos) > 20);
    }

    // 3. Automatic Hammer return spawns fire trail ground_zones; overlapping burn does not stack (0.5s spacing).
    {
        let (mut s, [d, _]) = TestServer::arena([
            Seat::rad(HeroId::DAWNBREAKER).learn(Ab::CELESTIAL_HAMMER, 1),
            Seat::dire(HeroId::AXE).at(arena_offset(750, 500)),
        ])
        .passive()
        .build();
        s.hero(d)
            .cast_on(Ab::CELESTIAL_HAMMER, arena_east(650))
            .until_cast();
        s.wait_until(5.5.s(), "automatic return fire trail", |s| {
            s.view_of(d)
                .ground_zones
                .iter()
                .any(|z| z.inflictor == dotaoss_proto::Inflictor::Ability(Ab::CONVERGE))
        });
    }
    {
        let (mut s, [d, axe]) = duel(
            HeroId::DAWNBREAKER,
            HeroId::AXE,
            100,
            1,
            &[(Ab::CELESTIAL_HAMMER, 1)],
        );
        s.hero(d)
            .cast_on(Ab::CELESTIAL_HAMMER, arena_east(700))
            .until_cast();
        s.advance(0.6.s());
        let m = s.checkpoint();
        s.hero(d).cast(Ab::CONVERGE);
        s.advance(2.9.s()); // the seventh burn falls just as the third second ends
        let q = s.events_for(axe).since(m).damaged(axe).by(Ab::CONVERGE);
        let (total, times) = (q.total(), q.times());
        let ok = times.windows(2).all(|w| {
            let g = w[1].saturating_sub(w[0]);
            g >= 460.ms() && g <= 540.ms()
        });
        // 8 every half second, however many flares he stands in.
        assert_eq!((times.len(), total), (6, 48), "times={times:?}");
        assert!(ok, "times={times:?}");
    }

    // 4. Solar Guardian `is_out_of_game`, `reset_hero` clears `BREAK_OF_DAWN`, and Hammer converge 700u cap.
    {
        let (mut s, [d, foe, ally]) = TestServer::arena([
            Seat::rad(HeroId::DAWNBREAKER)
                .level(18)
                .learn(Ab::SOLAR_GUARDIAN, 3)
                .scepter()
                .held(),
            Seat::dire(HeroId::PUDGE)
                .east(2000)
                .item(ItemId::HEART)
                .held(),
            Seat::rad(HeroId::SVEN).east(2080).held(),
        ])
        .build();
        let fpos = s.view(foe).pos;
        s.hero(d)
            .cast_on(Ab::SOLAR_GUARDIAN, fpos)
            .until_effect(d, Ef::SOLAR_GUARDIAN_AIR);
        assert!(s.view(d).is_out_of_game());
        s.expect_effect(d, Ef::BREAK_OF_DAWN);
        let _ = ally;
        s.hero(d).cast(Ab::DAWNBREAKER_LAND).until_cast();
        let creep = s.spawn_demo_melee_creep(d, Team::Dire, arena_east(900));
        s.hero(d).destroy(creep);
        s.advance(100.ms());
        s.expect_effect(d, Ef::BREAK_OF_DAWN);
        s.hero(d).reset_hero();
        s.advance(100.ms());
        s.expect_no_effect(d, Ef::BREAK_OF_DAWN);
    }
    {
        let (mut s, [d, _]) = duel(
            HeroId::DAWNBREAKER,
            HeroId::AXE,
            -300,
            1,
            &[(Ab::CELESTIAL_HAMMER, 1)],
        );
        s.hero(d)
            .cast_on(Ab::CELESTIAL_HAMMER, arena_east(700))
            .until_cast();
        s.advance(0.7.s());
        s.hero(d).at(arena_east(2200));
        let p0 = s.view(d).pos;
        s.hero(d).cast(Ab::CONVERGE);
        s.advance(3.s());
        assert_eq!(dist_units(p0, s.view(d).pos), 700);
    }
}
