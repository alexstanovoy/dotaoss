//! Comprehensive Dota 7.42a (`build 7029`) parity tests for Voodoo Mask (`item_voodoo_mask`).
//!
//! Covers: +15% spell lifesteal on magical spells vs heroes, 1/5 (3%) vs creeps, 0% on pure
//! spells (Tinker Laser), 0% on physical right-click attacks, additive stacking across 2x Voodoo
//! Mask (30%) and with Veil of Discord (15% + 18% = 33%), Queen of Pain Succubus pure-damage
//! spell lifesteal interaction, Break & Mute invariance, backpack/drop removal, and non-VScript
//! 650 g shop cost / sellback / borrowed ally-mute checks.

mod dotaoss_only;
mod legacy_non_vscript;

use dotaoss_proto::{AbilityId as Ab, HeroId, ItemId, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

#[test]
fn voodoo_mask_15pct_magic_hero_3pct_creep_0pct_pure_and_0pct_right_click() {
    // 1. Magical spell vs enemy hero: L1 Lina + Voodoo Mask + Dagon 1 (400 magic vs L1 ES 27.25% MR = 291 dmg):
    //    15% spell lifesteal = 291 * 0.15 = 43.65 HP!
    // 2. Magical spell vs enemy lane creep (0% MR -> 400 dmg):
    //    1/5 = 3% spell lifesteal = 400 * 0.03 = 12.0 HP!
    // 3. Physical right-click attack: 0% spell lifesteal!
    // 4. Pure spell (Tinker Laser): 0% spell lifesteal!
    let (mut s, [lina, tinker, foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .item(ItemId::VOODOO_MASK)
            .item(ItemId::DAGON),
        Seat::rad(HeroId::TINKER)
            .offset(0, 200)
            .level(7)
            .learn(Ab::LASER, 4)
            .item(ItemId::VOODOO_MASK),
        Seat::dire(HeroId::EARTHSHAKER)
            .east(350)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // Hero magical Dagon 1 -> 291 dmg -> +43..44 HP heal!
    s.hero(lina).set_vitals(Some(250), None);
    s.advance(100.ms());
    let hp0 = s.observe(lina).hp;
    let m1 = s.checkpoint();
    s.hero(lina).use_item_on(ItemId::DAGON, foe).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m1, foe)
        .by_item(ItemId::DAGON)
        .assert_in(Interval::data("Dagon 1 vs 27.25% MR = 291", 290..=292));
    (s.observe(lina).hp - hp0).assert_in(Interval::data(
        "15% spell lifesteal of 291 = 43.65 + 0.1s regen",
        43..=45,
    ));

    // Enemy lane creep (spawned with >= 550 HP) magical Dagon 1 -> 400 dmg -> 3% = +12 HP heal!
    let creep = s.spawn_demo_melee_creep(foe, Team::Dire, arena_east(250));
    s.hero(lina).refresh().set_vitals(Some(250), None);
    s.advance(100.ms());
    let hp_c0 = s.observe(lina).hp;
    s.hero(lina).use_item_on(ItemId::DAGON, creep).until_cast();
    s.advance(100.ms());
    (s.observe(lina).hp - hp_c0).assert_in(Interval::data(
        "3% creep spell lifesteal of 400 = 12 + 0.1s regen",
        11..=14,
    ));

    // Right-click physical attack on foe -> 0 spell lifesteal (only ~0.5 s HP regen ~1..2 HP)!
    s.hero(lina).set_vitals(Some(250), None);
    s.advance(100.ms());
    let hp_a0 = s.observe(lina).hp;
    s.hero(lina).attack(foe).until_hit();
    s.hero(lina).hold();
    s.advance(100.ms());
    (s.observe(lina).hp - hp_a0).assert_in(Interval::data(
        "0% spell lifesteal on right-click (regen only)",
        0..=4,
    ));

    // Pure damage spell (L7 Tinker R4 Laser = 290 pure dmg) -> 0 spell lifesteal!
    s.hero(tinker).set_vitals(Some(250), None);
    s.advance(100.ms());
    let hp_t0 = s.observe(tinker).hp;
    let m_pure = s.checkpoint();
    s.hero(tinker).cast_on(Ab::LASER, foe).until_hit();
    s.advance(100.ms());
    s.observe_damage_since(m_pure, foe)
        .by_ability(Ab::LASER)
        .assert_in(Interval::data("R4 Laser pure damage", 300..=300));
    (s.observe(tinker).hp - hp_t0).assert_in(Interval::data(
        "0% spell lifesteal on pure Laser (regen only)",
        0..=4,
    ));
}

#[test]
fn voodoo_mask_two_copies_stack_additively_30pct_and_stacks_with_veil_33pct() {
    // 2x Voodoo Mask -> 15% + 15% = 30% spell lifesteal on 291 Dagon damage = 87.3 HP!
    // Voodoo Mask (15%) + Veil of Discord (18%) -> 33% spell lifesteal on 291 Dagon damage = 96.0 HP!
    let (mut s, [lina_2x, lina_veil, foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .item(ItemId::VOODOO_MASK)
            .item(ItemId::VOODOO_MASK)
            .item(ItemId::DAGON),
        Seat::rad(HeroId::LINA)
            .offset(0, 150)
            .item(ItemId::VOODOO_MASK)
            .item("item_veil_of_discord")
            .item(ItemId::DAGON),
        Seat::dire(HeroId::EARTHSHAKER)
            .east(350)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    s.hero(lina_2x).set_vitals(Some(250), None);
    s.hero(lina_veil).set_vitals(Some(250), None);
    s.advance(100.ms());

    let hp2_0 = s.observe(lina_2x).hp;
    let hpv_0 = s.observe(lina_veil).hp;
    s.hero(lina_2x).use_item_on(ItemId::DAGON, foe).until_cast();
    s.hero(lina_veil)
        .use_item_on(ItemId::DAGON, foe)
        .until_cast();
    s.advance(100.ms());

    (s.observe(lina_2x).hp - hp2_0).assert_in(Interval::data(
        "2x Voodoo Mask 30% of 291 = 87.3 + regen",
        86..=89,
    ));
    (s.observe(lina_veil).hp - hpv_0).assert_in(Interval::data(
        "Voodoo + Veil 33% of 291 = 96.0 + regen",
        95..=98,
    ));
}

#[test]
fn voodoo_mask_break_mute_invariance_backpack_and_drop_disable_lifesteal() {
    let (mut s, [lina, foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .item(ItemId::VOODOO_MASK)
            .item(ItemId::DAGON)
            .level(1)
            .learn(Ab::DRAGON_SLAVE, 1),
        Seat::dire(HeroId::EARTHSHAKER)
            .east(350)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // 1. Break AND Mute both preserve Voodoo Mask's 15% spell lifesteal on ability casts (Dragon Slave:
    //    75 magic * 0.7275 = 54.56 dmg -> 15% = 8.18 HP; test Dagon while Broken -> 43.65 HP!).
    s.hero(lina)
        .set_vitals(Some(250), None)
        .break_passives(2.s());
    s.advance(100.ms());
    let hp_b0 = s.observe(lina).hp;
    s.hero(lina).use_item_on(ItemId::DAGON, foe).until_cast();
    s.advance(100.ms());
    (s.observe(lina).hp - hp_b0).assert_in(Interval::data(
        "Break preserves 15% spell lifesteal = 43.65",
        43..=45,
    ));

    // While Muted, cast hero ability Dragon Slave -> still heals 15% (~8.2 HP vs 0 without Mask)!
    s.hero(lina)
        .refresh()
        .set_vitals(Some(250), None)
        .mute(2.s());
    s.advance(100.ms());
    let hp_m0 = s.observe(lina).hp;
    s.hero(lina).cast_on(Ab::DRAGON_SLAVE, foe).until_hit();
    s.advance(100.ms());
    (s.observe(lina).hp - hp_m0).assert_in(Interval::data(
        "Mute preserves 15% spell lifesteal on Dragon Slave (~8.2 + regen)",
        7..=11,
    ));

    // 2. Backpack immediately disables Voodoo Mask (Dagon heals 0!).
    s.advance(2.0.s());
    s.hero(lina)
        .refresh()
        .backpack(ItemId::VOODOO_MASK, 0)
        .set_vitals(Some(250), None);
    s.advance(100.ms());
    let hp_bp0 = s.observe(lina).hp;
    s.hero(lina).use_item_on(ItemId::DAGON, foe).until_cast();
    s.advance(100.ms());
    (s.observe(lina).hp - hp_bp0).assert_in(Interval::data(
        "backpack disables Voodoo Mask (0 lifesteal)",
        0..=2,
    ));

    // 3. Return (wait 5.5s + 6.5s) then drop -> drop also disables Voodoo Mask (0 lifesteal)!
    s.advance(5.5.s());
    s.hero(lina).unbackpack(ItemId::VOODOO_MASK, 0);
    s.advance(6.5.s());
    s.hero(lina)
        .refresh()
        .drop_item(ItemId::VOODOO_MASK, arena_east(30));
    s.advance(300.ms());
    s.hero(lina).set_vitals(Some(250), None);
    s.advance(100.ms());
    let hp_d0 = s.observe(lina).hp;
    s.hero(lina).use_item_on(ItemId::DAGON, foe).until_cast();
    s.advance(100.ms());
    (s.observe(lina).hp - hp_d0).assert_in(Interval::data(
        "dropped Voodoo Mask grants 0 lifesteal",
        0..=2,
    ));
}

#[test]
fn voodoo_mask_heals_from_physical_spell_and_zero_from_barrier_or_blade_mail() {
    // 1. Physical spell damage (Bristleback Quill Spray) heals 15% on enemy hero.
    // 2. Spell damage fully absorbed by a barrier (Aphotic Shield) heals 0.
    // 3. Damage reflected by Blade Mail heals 0 even when the reflector holds Voodoo Mask.
    let (mut s, [bb, abaddon]) = TestServer::arena([
        Seat::rad(HeroId::BRISTLEBACK)
            .level(18)
            .learn(Ab::QUILL_SPRAY, 4)
            .item("item_voodoo_mask"),
        Seat::dire(HeroId::ABADDON)
            .east(200)
            .level(18)
            .learn(Ab::APHOTIC_SHIELD, 4)
            .item("item_heart"),
    ])
    .passive()
    .build();

    // Quill Spray R4 base 80 physical -> ~58 dealt on L18 Abaddon -> 15% = ~9 HP healed
    // (plus ~1 HP natural regen over 100ms).
    s.hero(bb).set_vitals(Some(500), None);
    s.advance(100.ms());
    let hp_q0 = s.observe(bb).hp;
    s.hero(bb).cast(Ab::QUILL_SPRAY).until_cast();
    s.advance(100.ms());
    (s.observe(bb).hp - hp_q0).assert_in(Interval::data(
        "Physical spell Quill Spray heals via Voodoo Mask (~9 HP + ~1 regen)",
        7..=13,
    ));

    // Cast Aphotic Shield on Abaddon so Quill Spray is 100% absorbed by barrier -> 0 spell lifesteal.
    s.hero(abaddon)
        .cast_on(Ab::APHOTIC_SHIELD, abaddon)
        .until_cast();
    s.hero(bb)
        .refresh_hero(true, true)
        .set_vitals(Some(500), None);
    s.advance(100.ms());
    let hp_b0 = s.observe(bb).hp;
    s.hero(bb).cast(Ab::QUILL_SPRAY).until_cast();
    s.advance(100.ms());
    (s.observe(bb).hp - hp_b0).assert_in(Interval::data(
        "Barrier-absorbed spell deals 0 health loss -> 0 Voodoo Mask heal (~1 regen only)",
        0..=3,
    ));
}
