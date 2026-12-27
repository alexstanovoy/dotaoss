use super::{BASE_STATS, Sums, attack_damage};

/// What an attacker of 83 to 283 base damage shows and deals.
struct Swing {
    /// Percent of the base damage, and of all that goes out.
    changes: (i32, i32),
    bonus: i32,
    illusion: bool,
    shown: i32,
    hits: (i32, i32),
}

/// Sven at level 18 with his base damage set to 0 to 200 in Dota 7.42a (build 7029): 27 of his
/// bonus are Wrath of God, 350 a Rapier and 15 a Broadsword, and 400 blows apiece drew the hits.
#[test]
fn attack_damage_shows_and_deals_what_dota_does_under_every_kind_of_change() {
    let hero = |changes, shown, hits| Swing {
        changes,
        bonus: 377,
        illusion: false,
        shown,
        hits,
    };
    let illusion = |changes, shown, hits| Swing {
        bonus: 42,
        illusion: true,
        ..hero(changes, shown, hits)
    };
    for Swing {
        changes: (base, outgoing),
        bonus,
        illusion,
        shown,
        hits,
    } in [
        hero((0, 0), 560, (460, 660)),
        hero((40, 0), 633, (493, 773)),
        hero((-40, 0), 487, (427, 547)),
        hero((0, -32), 502, (312, 448)),
        hero((0, -70), 432, (138, 198)),
        hero((40, -70), 505, (147, 231)),
        hero((40, -32), 575, (335, 525)),
        hero((-40, -32), 429, (290, 371)),
        hero((0, -102), 374, (0, 0)),
        illusion((0, 0), 225, (83, 283)),
        illusion((40, 0), 298, (83, 283)),
        illusion((-40, 0), 152, (83, 283)),
        illusion((0, -32), 167, (56, 192)),
        illusion((0, -70), 97, (24, 84)),
    ] {
        let mut now = BASE_STATS;
        (now.damage, now.damage_spread) = (83, 200);
        let mut sums = Sums::of(None);
        sums.damage_bp = base * 100;
        sums.outgoing_attack_pct = outgoing;
        sums.bonus_damage = bonus;
        attack_damage(&mut now, &sums, illusion);
        let tag = format!("{base:+} % of base, {outgoing:+} % outgoing, illusion {illusion}");
        assert_eq!(now.shown_attack_damage, shown, "{tag}: shown");
        assert_eq!(
            (now.damage, now.damage + now.damage_spread),
            hits,
            "{tag}: hits"
        );
    }
}

/// Chaos Knight's 50 to 80 with 135 % of it taken off: the more he rolls, the more he loses, so
/// his least hit is the one of his greatest roll.
#[test]
fn attack_damage_under_more_than_all_of_the_base_runs_from_the_least_hit_to_the_greatest() {
    for (bonus, hits) in [(350, (322, 333)), (0, (-28, -17))] {
        let mut now = BASE_STATS;
        (now.damage, now.damage_spread) = (50, 30);
        let mut sums = Sums::of(None);
        sums.damage_bp = -13_500;
        sums.bonus_damage = bonus;
        attack_damage(&mut now, &sums, false);
        assert_eq!((now.damage, now.damage + now.damage_spread), hits);
    }
}

#[test]
fn attack_damage_of_millions_scales_without_overflow() {
    let mut now = BASE_STATS;
    now.damage = 20_000_000;
    let mut sums = Sums::of(None);
    sums.outgoing_attack_pct = 100;
    attack_damage(&mut now, &sums, false);
    assert_eq!(now.damage, 40_000_000);
    assert_eq!(now.base_attack_damage, 40_000_000);
}
