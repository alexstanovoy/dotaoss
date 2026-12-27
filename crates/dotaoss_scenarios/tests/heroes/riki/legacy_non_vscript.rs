//! Legacy non-VScript Riki coverage: Eldwurm's Edda 5th rank, ground-zone private timer,
//! fog visibility, spectator kill/assist bonus XP, and L15R Rapier-exclusion exact delta.

use dotaoss_proto::{
    AbilityId as Ab, DamageKind, EffectId as Ef, EventKind, HeroId, ItemId, StatusFlags,
    TalentSlot, WorldView,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_EAST, ARENA_WEST, DurationExt, Seat, TestServer, arena_east};

use dotaoss_scenarios::helpers::{HOME, arena, home_dx};

#[test]
fn riki_legacy_edda_ground_zone_fog_assist_xp_and_procs() {
    // 1. Eldwurm's Edda 5th rank for Smoke Screen and Blink Strike.
    for ab in [Ab::SMOKE_SCREEN, Ab::BLINK_STRIKE] {
        let (mut s, [riki, foe]) = arena([
            Seat::rad(HeroId::RIKI)
                .at(HOME)
                .level(7)
                .learn(ab, 4)
                .item(ItemId::ELDWURMS_EDDA),
            Seat::dire(HeroId::PUDGE)
                .at(home_dx(250))
                .level(15)
                .no_auto_attack(),
        ]);
        s.hero(riki).consume_edda(ab);
        s.advance(50.ms());
        assert_eq!(s.view(riki).ability_level(ab), Some(5));
        if ab == Ab::SMOKE_SCREEN {
            let fpos = s.view(foe).pos;
            s.hero(riki).cast_on(ab, fpos).until_cast();
            s.advance(400.ms());
            s.expect_status(foe, StatusFlags::SILENCED);
        } else {
            let hp0 = s.view(foe).hp;
            s.hero(riki).cast_on(ab, foe).until_cast();
            s.advance(200.ms());
            assert!(s.view(foe).hp < hp0);
        }
    }

    // 2. Smoke Screen publishes visible ground zone with private remaining_ticks timer.
    {
        let (mut s, [riki, axe]) = arena([
            Seat::rad(HeroId::RIKI).learn(Ab::SMOKE_SCREEN, 1),
            Seat::dire(HeroId::AXE).at(ARENA_EAST),
        ]);
        let center = arena_east(200);
        s.hero(riki)
            .cast_on(Ab::SMOKE_SCREEN, center)
            .until_effect(axe, Ef::RIKI_SMOKE_SCREEN);
        let zone = |v: &WorldView| {
            v.ground_zones
                .iter()
                .find(|z| {
                    z.inflictor == dotaoss_proto::Inflictor::Ability(Ab::SMOKE_SCREEN)
                        && z.at == center
                        && z.shape == dotaoss_proto::ZoneShape::Circle { radius: 400 }
                })
                .map(|z| z.remaining)
        };
        assert_eq!(zone(&s.view_of(riki)), Some(dotaoss_proto::Ticks::new(135)));
        assert_eq!(zone(&s.view_of(axe)), Some(dotaoss_proto::Ticks::ZERO));
    }

    // 3. Cloak and Dagger fog concealment + assist bonus XP (+50).
    {
        let (mut s, [riki, ally, foe]) = TestServer::arena([
            Seat::rad(HeroId::RIKI)
                .at(HOME)
                .level(6)
                .learn(Ab::CLOAK_AND_DAGGER, 1),
            Seat::rad(HeroId::SVEN)
                .at(home_dx(150))
                .level(10)
                .item(ItemId::DAGON),
            Seat::dire(HeroId::SHADOW_FIEND)
                .at(home_dx(120))
                .level(1)
                .no_auto_attack(),
        ])
        .with_fog()
        .with_spectator()
        .build();
        s.wait_until(4.5.s(), "Riki fades into Cloak", |s| {
            s.view(riki).is_invisible()
        });
        assert!(!s.can_see(foe, riki));

        let xp0 = s.full_view().seat_player(riki).unwrap().xp();
        let m_hit = s.checkpoint();
        let _ = s.hero(riki).attack(foe);
        s.wait_until(2.s(), "Riki hits foe for assist credit", |s| {
            s.events_for(foe).since(m_hit).damaged(foe).any()
        });
        s.hero(riki).at(home_dx(-2500)).stop();
        s.hero(foe).damage(350, DamageKind::Pure);
        s.hero(ally).use_item_on(ItemId::DAGON, foe).until_cast();
        s.wait_until(1.s(), "ally kills foe", |s| !s.is_alive(foe));
        assert_eq!(s.full_view().seat_player(riki).unwrap().xp() - xp0, 50);
    }

    // 4. L15 Tricks talent scales ONLY base white damage, excluding Rapier bonus damage.
    {
        let measure = |with_talent: bool| {
            let (mut s, [riki, sven]) = arena([
                Seat::rad(HeroId::RIKI)
                    .level(15)
                    .learn(Ab::TRICKS_OF_THE_TRADE, 4)
                    .items([ItemId::RAPIER; 2]),
                Seat::dire(HeroId::SVEN)
                    .east(350)
                    .level(25)
                    .no_auto_attack(),
            ]);
            if with_talent {
                s.hero(riki).talent(TalentSlot::of::<3>());
            }
            s.hero(sven).root_self(10.s());
            let white = s.view(riki).attack_damage_min - 2 * (100 + 250);
            let extra = dotaoss_core::Damage::whole(white * 15 / 100)
                .mitigate(DamageKind::Physical, s.view(sven).armor, 0)
                .health();
            let hit = s
                .measure(sven, |s| {
                    let mark = s.checkpoint();
                    s.hero(riki)
                        .cast_on(Ab::TRICKS_OF_THE_TRADE, ARENA_WEST)
                        .until_cast();
                    s.wait_until(1.5.s(), "Tricks hits Sven", |s| {
                        s.events_for(sven)
                            .since(mark)
                            .damaged(sven)
                            .by_attack()
                            .any()
                    });
                })
                .damaged(sven)
                .by_attack()
                .amounts()[0];
            (hit, extra)
        };
        let (boosted, extra) = measure(true);
        let delta = boosted - measure(false).0;
        assert!((extra.to_int()..=-(-extra).to_int()).contains(&delta));
    }

    // 5. Tricks of the Trade triggers Morbid Mask lifesteal, Daedalus crit, and Skull Basher stun.
    {
        let (mut s, [riki, foe]) = arena([
            Seat::rad(HeroId::RIKI)
                .at(HOME)
                .level(25)
                .learn(Ab::TRICKS_OF_THE_TRADE, 4)
                .items([ItemId::MORBID_MASK, ItemId::DAEDALUS, ItemId::SKULL_BASHER])
                .pools(40, 100),
            Seat::dire(HeroId::PUDGE)
                .at(home_dx(150))
                .level(25)
                .no_auto_attack(),
        ]);
        let riki_hp0 = s.view(riki).hp;
        let foe_pos = s.view(foe).pos;
        let m0 = s.checkpoint();
        let mut saw_bash = false;
        for _ in 0..3 {
            s.hero(foe).set_pools(100, 100);
            s.hero(riki)
                .refresh_hero(true, true)
                .cast_on(Ab::TRICKS_OF_THE_TRADE, foe_pos)
                .until_cast();
            if s.wait_until_opt(2.2.s(), |s| s.view(foe).is_stunned()) {
                saw_bash = true;
            }
            s.wait_for_channel_end(riki, 2.5.s());
        }
        assert!(s.view(riki).hp > riki_hp0 + 100);
        assert!(
            s.events_for(foe)
                .since(m0)
                .all()
                .any(|ev| matches!(ev.kind, EventKind::Damaged { critical: true, .. })),
            "Tricks triggers Daedalus crit"
        );
        assert!(saw_bash, "Tricks triggers Skull Basher stun");
    }
}
