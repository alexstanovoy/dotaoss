//! Phantom Assassin Coup de Grace (R) / Deadly Focus (`MARK_OF_DEATH`) scenarios (build 7029).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, StatusFlags, TalentSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer};

#[test]
fn phantom_assassin_coup_de_grace_mark_of_death_crit_break_dispel_dagger_and_aegis() {
    // Build 7029 Coup de Grace:
    //   crit_chance = 17% (+10% L25R -> 27%), dagger_crit_chance = 34% (+10% L25R -> 44%),
    //   crit_bonus = 200 / 325 / 450%, Mark of Death duration = 6 / 8 / 10s, undispellable.
    //   - Break suppresses consuming Mark of Death (attack does not crit, mark stays intact!).
    //   - After Break ends, next melee attack crits for 450% and consumes Mark of Death.
    //   - Stifling Dagger also consumes Mark of Death and crits (base_dmg + attack*factor) * 4.50!
    //   - Dying with Aegis clears Mark of Death immediately.
    let (mut s, [pa, lion]) = TestServer::arena([
        Seat::rad(HeroId::PHANTOM_ASSASSIN)
            .level(25)
            .learn(Ab::STIFLING_DAGGER, 4)
            .learn(Ab::COUP_DE_GRACE, 3)
            .talent(TalentSlot::of::<7>())
            .item("item_hyperstone")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(140)
            .level(1)
            .items([ItemId::HEART, ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. Proc Mark of Death via real attacks (27% PRD -> reliably procs well within 6s).
    s.hero(pa).attack(lion);
    s.wait_effect(pa, Ef::MARK_OF_DEATH);
    s.hero(pa).stop();

    // Undispellable (Basic + Strong dispel keep MARK_OF_DEATH).
    s.hero(pa).dispel(true, true);
    s.observe(pa).has_effect(Ef::MARK_OF_DEATH).assert_true();

    // While Broken: attack does NOT crit (~118 dmg vs L1 Lion) and does NOT consume MARK_OF_DEATH!
    // L25 PA avg dmg = 139; 139 * 0.8475 = 118 (crit would be 139 * 4.5 * 0.8475 = 530).
    s.break_passives(pa, 2.s());
    let m_brk = s.checkpoint();
    s.hero(pa).attack(lion).until_hit_on(lion);
    s.hero(pa).stop();
    s.observe_damage_since(m_brk, lion)
        .by_attack()
        .assert_in(Interval::data(
            "Broken PA deals non-crit ~118 dmg",
            108..=130,
        ));
    s.observe(pa).has_effect(Ef::MARK_OF_DEATH).assert_true();
    s.wait_status_end(pa, StatusFlags::BROKEN);

    // Unbroken: next attack consumes MARK_OF_DEATH and deals exact 450% crit (~530 dmg)!
    // (Note: on live Dota 7029 a crit hit that consumes MARK_OF_DEATH may independently re-proc
    // a new MARK_OF_DEATH on the same hit, so consumption is proven by the exact 450% damage.)
    let m_crit = s.checkpoint();
    s.hero(pa).attack(lion).until_hit_on(lion);
    s.hero(pa).stop();
    s.observe_damage_since(m_crit, lion)
        .by_attack()
        .assert_in(Interval::data(
            "R3 Coup de Grace 450% crit on L25 PA (~139*4.5*0.8475 = 530)",
            515..=545,
        ));

    // 2. Proc Mark of Death again, then consume via Stifling Dagger -> crits (80 + 139*0.70)*4.5*0.8475 = 676!
    s.hero(pa).attack(lion);
    s.wait_effect(pa, Ef::MARK_OF_DEATH);
    s.hero(pa).stop();
    let m_dag = s.checkpoint();
    s.hero(pa)
        .cast_on(Ab::STIFLING_DAGGER, lion)
        .until_effect(lion, Ef::STIFLING_DAGGER_SLOW);
    s.observe_damage_since(m_dag, lion)
        .assert_in(Interval::data(
            "R3 Coup de Grace 450% crit on R4 Stifling Dagger = 676",
            655..=695,
        ));

    // 3. Dying with Aegis clears active Mark of Death immediately.
    s.hero(pa).item(ItemId::AEGIS).attack(lion);
    s.wait_effect(pa, Ef::MARK_OF_DEATH);
    s.hero(pa).stop();
    s.hero(pa).set_vitals(Some(10), None);
    s.hero(lion)
        .item(ItemId::DAGON)
        .use_item_on(ItemId::DAGON, pa)
        .until_cast();
    s.advance(300.ms());
    s.observe(pa).alive.assert_false();
    s.observe(pa).has_effect(Ef::MARK_OF_DEATH).assert_false();
}

#[test]
fn phantom_assassin_coup_de_grace_r1_6s_mark_duration_timeline() {
    // R1 Coup de Grace Mark of Death lasts 6.0s (alive at 5.2s, expired at 6.3s).
    let (mut s, [pa, lion]) = TestServer::arena([
        Seat::rad(HeroId::PHANTOM_ASSASSIN)
            .level(25)
            .learn(Ab::COUP_DE_GRACE, 1)
            .talent(TalentSlot::of::<7>())
            .item("item_hyperstone")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(140)
            .level(1)
            .items([ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(pa).attack(lion);
    s.wait_effect(pa, Ef::MARK_OF_DEATH);
    s.hero(pa).stop();
    s.advance(5.2.s());
    s.observe(pa).has_effect(Ef::MARK_OF_DEATH).assert_true();
    s.advance(1.1.s());
    s.observe(pa).has_effect(Ef::MARK_OF_DEATH).assert_false();
}
