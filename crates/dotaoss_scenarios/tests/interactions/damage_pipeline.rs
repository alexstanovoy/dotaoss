//! The layers one hit goes through: barriers and blocks, resistance and armor, reductions and
//! amplifications, what is returned of it, and what it takes of the health.

use dotaoss_proto::{DamageKind, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::ab_key as ab;
use dotaoss_testkit::{DurationExt, Interval, Seat, SeatHandle, TestServer, arena_east};

/// What stands on the one that is hit, in the order it was put on.
#[derive(Clone, Copy)]
enum Layer {
    /// Its own item, used with no target or on itself.
    Own(&'static str),
    OwnOnSelf(&'static str),
    /// The item of the ally beside it, used with no target or on it.
    Ally(&'static str),
    AllyOnIt(&'static str),
    /// An item of the one that hits.
    Foe(&'static str),
    Spell(&'static str),
    Carried(&'static str),
}
use Layer::*;

/// Lion, who sees the unseen, 400 west of a level 20 `hero` with `layers` on.
fn layered(hero: HeroId, layers: &[Layer]) -> (TestServer, SeatHandle, SeatHandle) {
    let mut lion = Seat::rad(HeroId::LION)
        .east(0)
        .facing(arena_east(900))
        .level(20)
        .item("item_gem");
    let mut victim = Seat::dire(hero)
        .east(400)
        .facing(arena_east(-900))
        .level(20);
    let mut ally = Seat::dire(HeroId::SHADOW_SHAMAN)
        .offset(600, 100)
        .facing(arena_east(-900))
        .level(20);
    for layer in layers {
        match layer {
            Own(key) | OwnOnSelf(key) | Carried(key) => victim = victim.item(*key),
            Ally(key) | AllyOnIt(key) => ally = ally.item(*key),
            Foe(key) => lion = lion.item(*key),
            Spell(key) => victim = victim.learn(ab(key), 3),
        }
    }
    let (mut s, [lion, victim, ally]) = TestServer::arena([lion, victim, ally]).passive().build();
    for layer in layers {
        match layer {
            Own(key) => {
                s.hero(victim).use_item(*key).until_cast();
            }
            OwnOnSelf(key) => {
                s.hero(victim).use_item_on(*key, victim).until_cast();
            }
            Ally(key) => {
                s.hero(ally).use_item(*key).until_cast();
            }
            AllyOnIt(key) => {
                s.hero(ally).use_item_on(*key, victim).until_cast();
            }
            Foe(key) => {
                s.hero(lion).use_item_on(*key, victim).until_cast();
            }
            Spell(key) => {
                s.hero(victim).cast(ab(key)).until_cast();
            }
            Carried(_) => continue,
        }
        s.advance(67.ms());
    }
    s.advance(400.ms());
    (s, lion, victim)
}

/// A hero, what stands on it, a lesser and a greater amount, and all the damage it has taken after
/// a magical, a physical and a pure hit of the one and then of the other.
type Scene = (HeroId, &'static [Layer], [u32; 2], [i32; 6]);

/// 0.62 of a magical hit gets through Lina's resistance at level 20, and 0.59 of a physical one
/// through her armor.
const SCENES: &[Scene] = &[
    (
        HeroId::LINA,
        &[],
        [200, 300],
        [124, 242, 442, 628, 805, 1105],
    ),
    (
        HeroId::LINA,
        &[Carried("item_cloak"), Carried("item_kaya")],
        [200, 300],
        [99, 217, 417, 565, 742, 1042],
    ),
    (
        HeroId::LINA,
        &[Carried("item_mage_slayer")],
        [200, 300],
        [102, 220, 420, 573, 750, 1050],
    ),
    (
        HeroId::LINA,
        &[Foe("item_orchid")],
        [100, 150],
        [62, 121, 221, 314, 403, 553],
    ),
    // The blast of the Ethereal Blade itself comes before the hits.
    (
        HeroId::LINA,
        &[Foe("item_ethereal_blade")],
        [200, 300],
        [424, 424, 624, 866, 866, 1166],
    ),
    (
        HeroId::LINA,
        &[Own("item_black_king_bar")],
        [200, 300],
        [50, 168, 168, 243, 420, 420],
    ),
    (
        HeroId::LINA,
        &[Own("item_ghost"), Carried("item_cloak")],
        [200, 300],
        [131, 131, 331, 528, 528, 828],
    ),
    (
        HeroId::LINA,
        &[OwnOnSelf("item_glimmer_cape"), Carried("item_cloak")],
        [200, 400],
        [0, 118, 318, 318, 553, 953],
    ),
    (
        HeroId::LINA,
        &[Ally("item_pipe"), OwnOnSelf("item_glimmer_cape")],
        [300, 500],
        [0, 177, 477, 477, 771, 1271],
    ),
    (
        HeroId::LINA,
        &[OwnOnSelf("item_glimmer_cape"), Ally("item_pipe")],
        [300, 500],
        [0, 177, 477, 477, 771, 1271],
    ),
    (
        HeroId::LINA,
        &[AllyOnIt("item_solar_crest")],
        [200, 400],
        [124, 124, 324, 572, 572, 972],
    ),
    (
        HeroId::LINA,
        &[AllyOnIt("item_solar_crest"), OwnOnSelf("item_glimmer_cape")],
        [200, 400],
        [0, 0, 200, 200, 200, 600],
    ),
    (
        HeroId::LINA,
        &[Carried("item_infused_raindrop")],
        [100, 300],
        [0, 59, 159, 345, 522, 822],
    ),
    (
        HeroId::MEDUSA,
        &[OwnOnSelf("item_glimmer_cape")],
        [200, 400],
        [0, 3, 7, 7, 12, 20],
    ),
    (
        HeroId::MEDUSA,
        &[AllyOnIt("item_solar_crest")],
        [200, 400],
        [3, 3, 7, 13, 13, 21],
    ),
    (
        HeroId::TEMPLAR_ASSASSIN,
        &[Spell("templar_assassin_refraction")],
        [100, 200],
        [0, 0, 0, 0, 0, 200],
    ),
];

#[test]
fn a_hit_meets_every_barrier_resistance_and_amplification_in_turn() {
    for &(hero, layers, amounts, taken) in SCENES {
        let (mut s, lion, victim) = layered(hero, layers);
        let mut taken = taken.into_iter();
        for amount in amounts {
            for kind in [DamageKind::Magical, DamageKind::Physical, DamageKind::Pure] {
                s.hero(lion).hit(victim, amount, kind);
                s.advance(67.ms());
                let expected = taken.next().expect("six hits, six totals");
                s.observe_damage(victim).assert_eq(expected);
            }
        }
    }
}

/// What twenty hits of 10 that Lina takes at level 1 leave of her health; `each` is what one is to
/// take of it.
fn worn_down(s: &mut TestServer, lion: SeatHandle, lina: SeatHandle, kind: DamageKind, each: i32) {
    s.hero(lina).set_vitals(Some(500), None);
    s.advance(34.ms());
    s.observe(lina).hp.assert_eq(500);
    for _ in 0..20 {
        s.hero(lion).hit(lina, 10, kind);
        s.advance(67.ms());
    }
    // 2.35 health regenerate each second, 60 to 80 ticks long.
    let left = 500 - 20 * each;
    s.observe(lina).hp.assert_in(Interval::data(
        "500 less twenty hits, and 4 to 7 regenerated",
        left + 4..=left + 7,
    ));
}

/// The 0.715 of a magical hit of 10 that gets through is 7.15, told and taken as 8.
#[test]
#[ignore = "pv3 RED: a hit takes the fraction of its damage and not the points it is told as; live leaves act 345, ours SOFT 363"]
fn a_hit_takes_whole_points_of_health() {
    let (mut s, [lion, lina]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .east(0)
            .facing(arena_east(900))
            .level(1),
        Seat::dire(HeroId::LINA)
            .east(400)
            .facing(arena_east(-900))
            .level(1),
    ])
    .passive()
    .build();
    worn_down(&mut s, lion, lina, DamageKind::Pure, 10);
    worn_down(&mut s, lion, lina, DamageKind::Magical, 8);
}

/// 300 dealt to one with Blade Mail and Black King Bar on: Blade Mail returns 0.85 of it as the
/// same kind, whatever the Bar keeps out. Lion's own resistance leaves 164 of a magical 255.
#[test]
#[ignore = "pv3 RED: pure damage that immunity keeps out has nothing to return; live returns it (act 419), ours does not (SOFT 164)"]
fn blade_mail_returns_the_pure_damage_that_a_black_king_bar_keeps_out() {
    let (mut s, lion, lina) = layered(
        HeroId::LINA,
        &[Own("item_blade_mail"), Own("item_black_king_bar")],
    );
    s.hero(lion).hit(lina, 300, DamageKind::Magical);
    s.advance(67.ms());
    s.observe_damage(lina).assert_eq(75);
    s.observe_damage(lion).assert_eq(164);
    s.hero(lion).hit(lina, 300, DamageKind::Pure);
    s.advance(67.ms());
    s.observe_damage(lina).assert_eq(75);
    s.observe_damage(lion).assert_eq(164 + 255);
}

/// Parity contract (code audit): Sand Storm reads spell amplification dynamically tick by tick; dropping Kaya
/// mid-Sand-Storm immediately lowers damage (`core/src/damage.rs:74`
/// `SNAPSHOT_AMP = &[AbilityId::SAND_STORM]` is a false snapshot rule).
#[test]
#[ignore = "pv3 RED: R4-039 Sand Storm snapshots spell amp via SNAPSHOT_AMP instead of reading Kaya dynamically (core/src/damage.rs:74)"]
fn sand_storm_reads_spell_amp_dynamically_when_kaya_is_dropped() {
    use dotaoss_proto::{AbilityId as Ab, ItemId};

    let (mut s, [sk, foe]) = TestServer::arena([
        Seat::rad(HeroId::SAND_KING)
            .level(18)
            .learn(Ab::SAND_STORM, 4)
            .item("item_kaya_and_sange")
            .item("item_kaya")
            .item("item_bloodstone"),
        Seat::dire(HeroId::PUDGE)
            .east(200)
            .level(18)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    // Control: full 4s with Kaya & Sange (+12% spell amp) carried.
    let m_kept = s.checkpoint();
    s.hero(sk).cast(Ab::SAND_STORM).until_cast();
    s.advance(4.0.s());
    let dmg_kept = s
        .events_for(sk)
        .since(m_kept)
        .damaged(foe)
        .by_ability(Ab::SAND_STORM)
        .total();

    // Subject: cast Sand Storm with Kaya & Sange carried, then immediately drop both Kaya items.
    s.hero(sk).refresh_hero(true, true);
    s.advance(20.s());
    let m_drop = s.checkpoint();
    s.hero(sk).cast(Ab::SAND_STORM).until_cast();
    s.advance(100.ms());
    s.hero(sk).drop_item("item_kaya_and_sange", arena_east(-80));
    s.hero(sk).drop_item("item_kaya", arena_east(-80));
    s.advance(3.9.s());
    let dmg_dropped = s
        .events_for(sk)
        .since(m_drop)
        .damaged(foe)
        .by_ability(Ab::SAND_STORM)
        .total();

    // Dropping +12% spell amp mid-Sand-Storm must visibly reduce total 4s damage (by ~10%).
    assert!(
        dmg_dropped * 100 <= dmg_kept * 94,
        "Sand Storm must read spell amp dynamically when Kaya is dropped (kept={dmg_kept}, dropped={dmg_dropped})"
    );
}

/// A spell barrier absorbs exact fractional post-mitigation damage without silently discarding
/// fractional points via `taken.floor()` (`hitting.rs:3806`).
#[test]
#[ignore = "pv3 RED: R4-040 spell barrier truncates absorbed hits via taken.floor(), discarding fractional damage (hitting.rs:3806)"]
fn spell_barrier_absorbs_exact_fractional_damage_without_floor_truncation() {
    use dotaoss_proto::{AbilityId as Ab, EffectId as Ef};

    // L1 Abaddon (19 INT -> 27.37% MR -> 0.7263x) with R1 Aphotic Shield (120 barrier):
    // Each magical hit of 11 raw deals 11 * 0.7263 = 7.9893 post-MR (floor = 7).
    // 14 hits = 14 * 7.9893 = 111.85 < 120 (positive control: shield stays up).
    // 2 more hits (16 total) reach 16 * 7.9893 = 127.83 >= 120 and must break the shield.
    // Buggy `taken.floor()` deducts only 16 * 7 = 112 < 120, leaving 8 barrier and keeping it up!
    let (mut s, [abaddon, foe]) = TestServer::arena([
        Seat::rad(HeroId::ABADDON)
            .level(1)
            .learn(Ab::APHOTIC_SHIELD, 1),
        Seat::dire(HeroId::LION).east(300).level(1),
    ])
    .passive()
    .build();
    s.hero(abaddon)
        .cast_on(Ab::APHOTIC_SHIELD, abaddon)
        .until_cast();
    s.observe(abaddon)
        .has_effect(Ef::APHOTIC_SHIELD)
        .assert_true();
    for _ in 0..14 {
        s.hero(foe).hit(abaddon, 11, DamageKind::Magical);
    }
    s.advance(100.ms());
    // Positive control: 14 hits (111.85 post-MR) do not exhaust the 120-point barrier.
    s.observe(abaddon)
        .has_effect(Ef::APHOTIC_SHIELD)
        .assert_true();

    // 2 more hits (16 total = 127.83 >= 120; floored = 112 < 120) must break the shield.
    for _ in 0..2 {
        s.hero(foe).hit(abaddon, 11, DamageKind::Magical);
    }
    s.advance(100.ms());
    s.observe(abaddon)
        .has_effect(Ef::APHOTIC_SHIELD)
        .assert_false();
}
