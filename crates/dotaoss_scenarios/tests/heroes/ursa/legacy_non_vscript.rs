//! Legacy non-VScript Ursa coverage: Ability Draft non-Ursa body + reset_hero determinism,
//! Earthshock stun-mid-hop interrupt, Overpower building charge, and Fury Swipes non-crit scaling.

use dotaoss_core::exact_attack_speed;
use dotaoss_proto::{DraftedKit, RulePreset, SlotId};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::ServerKits as _;
use dotaoss_scenarios::helpers::prelude::*;

fn me() -> Seat {
    Seat::rad(Hero::URSA)
}

#[test]
fn ursa_legacy_ability_draft_determinism_building_charge_midhop_stun_and_non_crit_swipes() {
    // 1. Stun mid-hop interrupts Earthshock without dealing landing slam damage.
    {
        let (mut s, [ursa, foe]) = duel(
            me().level(25)
                .skills(&[(Ab::EARTHSHOCK, 4), (Ab::FURY_SWIPES, 4)]),
            pudge_at(350),
        );
        s.hero(ursa).at(ARENA_WEST).face_toward(foe);
        assert_no_ab_dmg(&mut s, ursa, foe, Ab::EARTHSHOCK, |s| {
            s.hero(ursa).cast(Ab::EARTHSHOCK).until_cast();
            s.hero(foe).stun(ursa, 1.s());
            s.advance(0.5.s());
        });
    }

    // 2. Overpower exact +400 AS and attacking an enemy tower spends a charge.
    {
        let (mut s, [ursa, _foe]) = arena_facing([
            me().level(25).learn(Ab::OVERPOWER, 4),
            pudge_at(300).passive(),
        ]);
        let as0 = exact_attack_speed(s.view(ursa).as_view()).to_int();
        s.hero(ursa).cast(Ab::OVERPOWER).until_cast();
        assert_eq!(
            exact_attack_speed(s.view(ursa).as_view()).to_int(),
            as0 + 400
        );
        let (tower_id, tower_pos) = s
            .view_of(ursa)
            .units()
            .find(|u| {
                u.team == Team::Dire
                    && u.kind == UnitKind::Tower
                    && (u.statuses.bits & Sf::INVULNERABLE) == 0
            })
            .map(|u| (u.id, u.pos))
            .expect("vulnerable Dire Tier 1 tower");
        let tower = s.unit_handle(ursa, tower_id);
        s.hero(ursa).at(east(tower_pos, -140));
        let before_tower = s.view(ursa).effect_stacks(Ef::OVERPOWER).unwrap();
        s.hero(ursa).attack(tower).until_hit().stop();
        assert_eq!(
            s.view(ursa).effect_stacks(Ef::OVERPOWER),
            Some(before_tower - 1)
        );
    }

    // 3. Ability Draft non-Ursa body + reset_hero + bit-determinism.
    {
        let run = || {
            let (mut s, [sven, _foe]) = TestServer::builder()
                .arena_defaults()
                .seed(42)
                .facing_each_other()
                .ability_draft(vec![
                    DraftedKit::from_picks(
                        SlotId::of::<0>(),
                        [Ab::MAUL, Ab::OVERPOWER, Ab::FURY_SWIPES],
                        Ab::URSA_ENRAGE,
                    ),
                    DraftedKit::from_picks(
                        SlotId::of::<1>(),
                        [Ab::MEAT_HOOK, Ab::ROT, Ab::FLESH_HEAP],
                        Ab::DISMEMBER,
                    ),
                ])
                .seats([
                    Seat::rad(Hero::SVEN)
                        .at(ARENA_WEST)
                        .level(7)
                        .learn(Ab::OVERPOWER, 4),
                    pudge_at(150),
                ])
                .build();
            let (base_s, [base_sven, _]) =
                TestServer::arena_duel_facing(Hero::SVEN, Hero::PUDGE, 150);
            let base_dmg = base_s.view(base_sven).attack_damage_min;
            drop(base_s);
            assert!(s.view(sven).attack_damage_min > base_dmg);
            s.hero(sven)
                .cast(Ab::OVERPOWER)
                .until_effect(sven, Ef::OVERPOWER);
            s.hero(sven).reset_hero();
            s.advance(0.1.s());
            s.expect_no_effect(sven, Ef::OVERPOWER);
            (
                s.view(sven).pos,
                s.view(sven).hp,
                s.view(sven).attack_damage_min,
            )
        };
        assert_eq!(run(), run(), "Ursa simulation must be bit-deterministic");
    }

    // 4. H3-233 (M6): Fury Swipes bonus physical damage is NOT multiplied by Daedalus crit.
    {
        const RIVER: Vec2 = Vec2::from_ints(8700, 8800);
        let (mut s, [ursa, axe]) = TestServer::arena([
            me().at(RIVER)
                .level(19)
                .max_abilities()
                .items([Item::DAEDALUS; 4])
                .item("item_moon_shard"),
            Seat::dire(Hero::AXE)
                .at(east(RIVER, 120))
                .level(26)
                .items([Item::HEART; 6])
                .refresh(),
        ])
        .preset(RulePreset::SoloMid)
        .seed(19)
        .build();

        let armor = f64::from(s.view(axe).armor.raw) / f64::from(Fixed::ONE.raw);
        let (mut crit_hits, mut non_crit_count) = (Vec::new(), 0usize);
        s.hero(ursa).attack(axe);

        let deadline = s.game_time() + 25.s();
        while crit_hits.len() < 10 && s.game_time() < deadline {
            let log = s.measure(ursa, |s| s.advance(0.5.s()));
            let phys = log.damaged(axe).kind(Dk::Physical).positive();
            let crits = phys.critical().amounts();
            let all = phys.amounts();
            non_crit_count += all.len().saturating_sub(crits.len());
            crit_hits.extend(crits);
            if s.view(axe).hp < s.view(axe).max_hp / 2 {
                s.hero(axe).set_pools(100, 100);
            }
        }
        assert!(crit_hits.len() >= 6);
        let armor_mult = 1.0 - (0.06 * armor) / (1.0 + 0.06 * armor.abs());
        let max_expected =
            ((crit_hits.len() + non_crit_count) as f64 * 42.0 * armor_mult * 1.15) as i32;
        let actual_delta = *crit_hits.last().unwrap() - crit_hits[0];
        assert!(
            actual_delta <= max_expected,
            "actual={actual_delta}, max={max_expected}"
        );
    }
}
