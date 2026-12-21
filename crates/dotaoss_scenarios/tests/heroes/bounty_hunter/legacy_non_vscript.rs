//! Non-VScript legacy coverage for Bounty Hunter: unreliable/reliable gold accounting,
//! Jinada gold steal, Track kill/deny/ally bonus gold, Big Game Hunter top-3 net worth gold,
//! manual Jinada attack-cycle gating, Shuriken in-flight projectile visibility, team-hidden
//! Track debuff visibility, and seeded equal-distance bounce tie-breaking.

use dotaoss_proto::{
    AbilityId as Ab, EffectId as Ef, EventKind, HeroId, Inflictor, ItemId, TalentSlot, Vec2,
};
use dotaoss_scenarios::helpers::{ab_dmg, duel, land_attack, pvs_pudge, vs_pudge};
use dotaoss_testkit::{DurationExt, Seat, TestServer, offset};

fn is_tracked(
    s: &TestServer,
    b: dotaoss_testkit::SeatHandle,
    foe: dotaoss_testkit::SeatHandle,
) -> bool {
    s.view_of(b)
        .seat_hero(foe)
        .is_some_and(|u| u.has_effect(Ef::BOUNTY_HUNTER_TRACK))
}

#[test]
fn bounty_hunter_legacy_gold_steal_track_payouts_big_game_hunter_and_visibility() {
    // 1. Jinada gold steal (36 base, +50 L20L = 86, Break = 0, Scepter Shuriken steals gold).
    {
        let (mut s, [b, foe, _]) = TestServer::arena([
            Seat::rad(HeroId::BOUNTY_HUNTER)
                .level(25)
                .skills(&[(Ab::SHURIKEN_TOSS, 4), (Ab::JINADA, 4)])
                .held(),
            Seat::dire(HeroId::PUDGE)
                .east(120)
                .gold(500)
                .item(ItemId::HEART)
                .held(),
            Seat::dire(HeroId::SVEN).east(900),
        ])
        .build();
        let (bg0, fg0) = (s.player(b).gold(), s.player(foe).gold());
        land_attack(&mut s, b, foe);
        assert_eq!(
            (s.player(b).gold() - bg0, fg0 - s.player(foe).gold()),
            (36, 36)
        );
        s.hero(b)
            .talent(TalentSlot::of::<4>())
            .talent(TalentSlot::of::<6>())
            .refresh_hero(true, true);
        let bg1 = s.player(b).gold();
        land_attack(&mut s, b, foe);
        assert_eq!(s.player(b).gold() - bg1, 86);
        assert!(s.view(b).ability_ready(Ab::JINADA));

        s.hero(b).scepter().refresh_hero(true, true);
        let (bg2, fg2) = (s.player(b).gold(), s.player(foe).gold());
        s.hero(b).cast_on(Ab::SHURIKEN_TOSS, foe).until_cast();
        s.wait_until(1.5.s(), "Scepter Shuriken steals gold", |s| {
            s.player(b).gold() > bg2 && s.player(foe).gold() < fg2
        });

        s.break_passives(b, 4.s());
        let bg3 = s.player(b).gold();
        land_attack(&mut s, b, foe);
        assert_eq!(s.player(b).gold(), bg3);
    }

    // 2. Manual Jinada waits for previous attack cycle.
    {
        let (mut s, [b, foe]) = vs_pudge(HeroId::BOUNTY_HUNTER, 120, 1, &[]);
        s.hero(foe).add_gold(500);
        s.hero(b).attack(foe).until_hit_on(foe);
        let g0 = s.player(b).gold();
        s.hero(b).learn(Ab::JINADA, 1);
        s.hero(b).try_cast_on(Ab::JINADA, foe).allow_rejected();
        s.advance(150.ms());
        assert_eq!(s.player(b).gold(), g0);
        assert!(s.view(b).ability_ready(Ab::JINADA));
    }

    // 3. Track pays unreliable bonus gold (240 self / 120 nearby ally at R3).
    {
        let payout = |track: bool| {
            let (mut s, [b, foe, ally, _, _, _]) = TestServer::arena([
                Seat::rad(HeroId::BOUNTY_HUNTER)
                    .level(18)
                    .skills(&[(Ab::SHURIKEN_TOSS, 4), (Ab::TRACK, 3)]),
                Seat::dire(HeroId::PUDGE).east(400),
                Seat::rad(HeroId::LION).offset(400, 100),
                Seat::dire(HeroId::SVEN).east(2000).gold(5000),
                Seat::dire(HeroId::SVEN).east(2100).gold(5000),
                Seat::dire(HeroId::SVEN).east(2200).gold(5000),
            ])
            .passive()
            .build();
            if track {
                s.hero(b).cast_on(Ab::TRACK, foe).until_cast();
                assert!(is_tracked(&s, b, foe));
            }
            let r0 = [
                s.player(b).reliable_gold.unwrap(),
                s.player(ally).reliable_gold.unwrap(),
            ];
            let u0 = [
                s.player(b).unreliable_gold().unwrap(),
                s.player(ally).unreliable_gold().unwrap(),
            ];
            s.hero(foe).set_pools(1, 100);
            s.hero(b).cast_on(Ab::SHURIKEN_TOSS, foe).until_cast();
            s.wait_death(foe);
            (
                [
                    s.player(b).reliable_gold.unwrap() - r0[0],
                    s.player(ally).reliable_gold.unwrap() - r0[1],
                ],
                [
                    s.player(b).unreliable_gold().unwrap() - u0[0],
                    s.player(ally).unreliable_gold().unwrap() - u0[1],
                ],
            )
        };
        let ((rp, up), (rt, ut)) = (payout(false), payout(true));
        assert_eq!(rt, rp);
        assert_eq!([ut[0] - up[0], ut[1] - up[1]], [240, 120]);
    }

    // 4. Track L15L bonus gold + Big Game Hunter top-3 net worth kill bonus vs #4.
    {
        let (mut s, [b, foe]) = pvs_pudge(
            HeroId::BOUNTY_HUNTER,
            400,
            18,
            &[(Ab::SHURIKEN_TOSS, 4), (Ab::TRACK, 3)],
        );
        s.hero(b).talent(TalentSlot::of::<2>());
        s.hero(b).cast_on(Ab::TRACK, foe).until_cast();
        s.hero(foe).set_pools(1, 100);
        let g0 = s.player(b).gold();
        s.hero(b).cast_on(Ab::SHURIKEN_TOSS, foe).until_cast();
        s.wait_death(foe);
        assert!(s.player(b).gold() - g0 > 500);

        let kill_gold = |top3: bool| {
            let (mut st, [b, f, d1, d2, d3]) = TestServer::arena([
                Seat::rad(HeroId::BOUNTY_HUNTER)
                    .level(18)
                    .learn(Ab::SHURIKEN_TOSS, 4)
                    .held(),
                Seat::dire(HeroId::PUDGE).east(350).hp(10),
                Seat::dire(HeroId::SVEN).east(2000),
                Seat::dire(HeroId::SVEN).east(2100),
                Seat::dire(HeroId::SVEN).east(2200),
            ])
            .build();
            if top3 {
                st.hero(f).add_gold(5000);
            } else {
                for r in [d1, d2, d3] {
                    st.hero(r).add_gold(5000);
                }
            }
            let g0 = st.player(b).gold();
            st.hero(b).cast_on(Ab::SHURIKEN_TOSS, f).until_cast();
            st.wait_death(f);
            st.player(b).gold() - g0
        };
        assert!(kill_gold(true) > kill_gold(false));
    }

    // 5. Track debuff is hidden from enemies, pays bonus gold on deny, and Shuriken is projected in-flight.
    {
        let (mut s, [b, axe]) = duel(
            HeroId::BOUNTY_HUNTER,
            HeroId::AXE,
            340,
            6,
            &[(Ab::SHURIKEN_TOSS, 1), (Ab::TRACK, 1)],
        );
        s.hero(axe).root_self(10.s()).disarm_self(10.s());
        s.hero(b).cast_on(Ab::TRACK, axe).until_cast();
        let aid = s.entity_of(b, axe).unwrap();
        s.wait_until(1.s(), "Radiant sees Track", |s| {
            s.view_of(b)
                .unit(aid)
                .is_some_and(|u| u.has_effect(Ef::BOUNTY_HUNTER_TRACK))
        });
        s.expect_no_effect(axe, Ef::BOUNTY_HUNTER_TRACK);

        let m = s.checkpoint();
        s.hero(b).cast_on(Ab::SHURIKEN_TOSS, axe);
        let saw = s.observe_until(
            "Shuriken flies and damages Axe",
            |s| {
                s.view_of(b)
                    .projectiles
                    .iter()
                    .any(|p| p.inflictor == Some(Inflictor::Ability(Ab::SHURIKEN_TOSS)))
            },
            |s| ab_dmg(s, b, m, axe, Ab::SHURIKEN_TOSS) > 0,
        );
        assert!(saw);
    }

    // 6. Track pays bonus gold when tracked enemy is denied.
    {
        const MID: Vec2 = Vec2::from_ints(8400, 8400);
        let (mut s, [b, qop, axe, sven]) = TestServer::arena([
            Seat::rad(HeroId::BOUNTY_HUNTER)
                .at(MID)
                .level(6)
                .learn(Ab::TRACK, 1),
            Seat::rad(HeroId::QUEEN_OF_PAIN)
                .at(offset(MID, 0, 250))
                .learn(Ab::SHADOW_STRIKE, 1),
            Seat::dire(HeroId::AXE).at(offset(MID, 350, 0)),
            Seat::dire(HeroId::SVEN).at(offset(MID, 430, 0)),
        ])
        .build();
        s.hero(axe).root_self(15.s()).disarm_self(15.s());
        s.hero(sven).root_self(15.s());
        s.hero(b).cast_on(Ab::TRACK, axe).until_cast();
        s.hero(qop)
            .cast_on(Ab::SHADOW_STRIKE, axe)
            .until_effect(axe, Ef::QOP_SHADOW_STRIKE);
        s.hero(b).at(offset(MID, -400, 0));
        s.hero(qop).at(offset(MID, -400, 250));
        s.hero(sven).item(ItemId::RAPIER);
        s.hero(axe).set_pools(15, 100);
        let (g0, m) = (s.player(b).gold(), s.checkpoint());
        s.hero(sven).attack(axe);
        s.wait_until(2.s(), "Sven denies Axe", |s| {
            s.events_for(sven)
                .since(m)
                .all()
                .any(|e| matches!(e.kind, EventKind::Died { denied: true, .. }))
        });
        assert!(s.player(b).gold() - g0 >= 80);
    }

    // 7. Equal-distance Shuriken bounce breaks ties by seed, not slot order.
    {
        const MID: Vec2 = Vec2::from_ints(8400, 8400);
        let (mut sven_n, mut viper_n) = (0usize, 0usize);
        for seed in 1u8..=20 {
            let (mut s, [b, axe, sven, viper]) = TestServer::arena([
                Seat::rad(HeroId::BOUNTY_HUNTER)
                    .at(MID)
                    .level(6)
                    .skills(&[(Ab::SHURIKEN_TOSS, 1), (Ab::TRACK, 1)]),
                Seat::dire(HeroId::AXE).at(offset(MID, 200, 0)),
                Seat::dire(HeroId::SVEN).at(offset(MID, 200, 650)),
                Seat::dire(HeroId::VIPER).at(offset(MID, 200, -650)),
            ])
            .master_key([seed; 32])
            .wtf(true)
            .build();
            for seat in [axe, sven, viper] {
                s.hero(seat).root_self(15.s()).disarm_self(15.s());
            }
            s.hero(b)
                .cast_on(Ab::TRACK, sven)
                .until_cast()
                .cast_on(Ab::TRACK, viper)
                .until_cast();
            let (sid, vid) = (
                s.entity_of(b, sven).unwrap(),
                s.entity_of(b, viper).unwrap(),
            );
            let first = s
                .measure(b, |s| {
                    s.hero(b).cast_on(Ab::SHURIKEN_TOSS, axe).until_cast();
                    s.advance(1.5.s());
                })
                .all()
                .find_map(|e| match e.kind {
                    EventKind::Damaged {
                        target,
                        inflictor: Some(Inflictor::Ability(Ab::SHURIKEN_TOSS)),
                        ..
                    } if target == sid || target == vid => Some(target),
                    _ => None,
                });
            if first == Some(sid) {
                sven_n += 1;
            } else {
                viper_n += 1;
            }
        }
        assert!(sven_n > 0 && viper_n > 0, "sven={sven_n}, viper={viper_n}");
    }

    // 8. Legacy Ember Scepter Fire Remnant mana check that shared a test with BH Scepter CD.
    {
        let (mut s, [b, ember, axe]) = TestServer::arena([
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
        s.hero(b).cast_on(Ab::SHURIKEN_TOSS, axe).until_cast();
        assert_eq!(
            s.view(b).ability_cooldown_remaining(Ab::SHURIKEN_TOSS),
            5.s()
        );
        assert_eq!(
            s.view(ember).ability(Ab::ACTIVATE_FIRE_REMNANT).mana_cost,
            Some(150)
        );
    }
}
