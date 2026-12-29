//! Greater Bash (`spirit_breaker_greater_bash`), Planar Pocket (`spirit_breaker_planar_pocket`),
//! and Nether Strike (`spirit_breaker_nether_strike`, Dota 7.42a build 7029).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId, TalentSlot, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east, arena_offset};

use super::fx;

#[test]
fn greater_bash_bkb_pierce_break_and_l25r_talent() {
    // Greater Bash: Magical damage (24/28/32/36% MS, +20% L25R -> 56%), pierces BKB stun,
    // passive attack proc disabled by Break (Silver Edge).
    let (mut s, [sb, foe]) = TestServer::arena([
        Seat::rad(HeroId::SPIRIT_BREAKER)
            .level(25)
            .learn(Ab::GREATER_BASH, 4)
            .learn(Ab::NETHER_STRIKE, 3)
            .item("item_moon_shard"),
        Seat::dire(HeroId::LION)
            .east(120)
            .level(20)
            .item("item_black_king_bar")
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // Passive attack proc under BKB pierces BKB stun & applies GREATER_BASH_KNOCKBACK + BULL_RUSH.
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.hero(sb).attack(foe);
    s.wait_effect(foe, Ef::GREATER_BASH_KNOCKBACK);
    s.hero(sb).stop();
    s.observe(foe).stunned.assert_true();
    s.observe(sb).has_effect(Ef::BULL_RUSH).assert_true();

    // Wait out BKB + bash, then apply Silver Edge Break -> 0 Greater Bash procs over 3.5s of fast hits.
    s.advance(10.s());
    s.hero(foe).refresh();
    s.apply_silver_edge_break(sb);
    s.observe(sb).broken.assert_true();

    let m_brk = s.checkpoint();
    s.hero(sb).attack(foe);
    s.advance(3.5.s());
    s.hero(sb).stop();
    s.observe_damage_since(m_brk, foe)
        .by_ability(Ab::GREATER_BASH)
        .assert_eq(0);

    // Wait Break end, take L25R (+20% Greater Bash damage -> 56% of 295 = 165.2 Magical)
    // and verify via Nether Strike (deterministic single Greater Bash).
    s.advance(4.5.s());
    s.hero(sb)
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<2>())
        .talent(TalentSlot::of::<4>())
        .talent(TalentSlot::of::<7>())
        .refresh()
        .at(arena_east(0));
    s.hero(foe).refresh().at(arena_east(250));
    s.advance(100.ms());
    let m_l25r = s.checkpoint();
    s.hero(sb)
        .cast_on(Ab::NETHER_STRIKE, foe)
        .until_effect(foe, Ef::GREATER_BASH_KNOCKBACK);
    s.hero(sb).stop();
    s.observe_damage_since(m_l25r, foe)
        .by_ability(Ab::GREATER_BASH)
        .assert_in(Interval::data(
            "L25R R4 Greater Bash 56% of 295 MS vs L20 Lion MR",
            104..=120,
        ));
}

#[test]
fn greater_bash_bkb_pierce_damage_reduced_by_bkb_magic_resistance() {
    // R4 Greater Bash via Nether Strike against BKB'd L1 Axe (27.25% base MR, 60% BKB MR -> 0.291 mult):
    // Both Nether Strike (102) and Greater Bash (34 live / 31 dotaoss due to +8% BULL_RUSH timing RED)
    // are reduced by BKB's 60% magic resistance while piercing BKB stun.
    let (mut s, [sb, foe]) = TestServer::arena([
        Seat::rad(HeroId::SPIRIT_BREAKER)
            .level(18)
            .learn(Ab::GREATER_BASH, 4)
            .learn(Ab::NETHER_STRIKE, 3),
        Seat::dire(HeroId::AXE)
            .east(200)
            .level(1)
            .item("item_black_king_bar"),
    ])
    .passive()
    .build();

    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let m_bkb = s.checkpoint();
    s.hero(sb)
        .cast_on(Ab::NETHER_STRIKE, foe)
        .until_effect(foe, Ef::GREATER_BASH_KNOCKBACK);
    s.hero(sb).stop();
    s.observe(foe).stunned.assert_true();
    s.observe_damage_since(m_bkb, foe)
        .by_ability(Ab::NETHER_STRIKE)
        .assert_eq(102);
    // 31 in dotaoss (pre-BULL_RUSH 295 MS) vs 34 on live Dota 7029 (+8% BULL_RUSH pinned in
    // `charge_of_darkness_arrival_applies_bull_rush_and_dynamic_kaya_sange`).
    s.observe_damage_since(m_bkb, foe)
        .by_ability(Ab::GREATER_BASH)
        .assert_in(Interval::data(
            "R4 Greater Bash Magical damage reduced by BKB 60% MR (31 dotaoss / 34 live via BULL_RUSH pre-apply RED)",
            30..=35,
        ));
}

#[test]
fn greater_bash_does_not_grant_legacy_17_pct_speed_buff() {
    // In Dota 7.42a build 7029, Empowering Haste (`bull_rush`, +8% MS on hero stun) replaced
    // the legacy +17% `modifier_spirit_breaker_greater_bash_speed` buff. After Nether Strike
    // bashes a single enemy hero, live Dota 7029 grants ONLY +8% MS (295 * 1.08 = 318.6) and
    // NO `modifier_spirit_breaker_greater_bash_speed`.
    let (mut s, [sb, foe]) = TestServer::arena([
        Seat::rad(HeroId::SPIRIT_BREAKER)
            .level(18)
            .learn(Ab::GREATER_BASH, 4)
            .learn(Ab::NETHER_STRIKE, 3),
        Seat::dire(HeroId::AXE).east(250).level(15),
    ])
    .passive()
    .build();

    // Control: base MS is 295 in both engines.
    s.observe(sb).move_speed.assert_eq(fx(295));

    s.hero(sb)
        .cast_on(Ab::NETHER_STRIKE, foe)
        .until_effect(foe, Ef::GREATER_BASH_KNOCKBACK);
    s.hero(sb).stop();
    // Control: Empowering Haste (`BULL_RUSH`) IS applied on hero bash in both engines.
    s.observe(sb).has_effect(Ef::BULL_RUSH).assert_true();
    // Live Dota 7029 does NOT apply legacy GREATER_BASH_SPEED (+17%), so MS is 318.6 (not 368.75).
    s.observe(sb)
        .has_effect(Ef::GREATER_BASH_SPEED)
        .assert_false();
    s.observe(sb)
        .move_speed
        .assert_eq(Fixed::from_ratio(295 * 108, 100));
}

#[test]
fn spirit_breaker_standard_kit_never_bashes_with_skull_basher() {
    // Native Spirit Breaker (even without Greater Bash learned) cannot proc Skull Basher.
    let (mut s, [sb, foe]) = TestServer::arena([
        Seat::rad(HeroId::SPIRIT_BREAKER)
            .level(10)
            .item("item_basher")
            .item("item_moon_shard")
            .item("item_moon_shard"),
        Seat::dire(HeroId::LION)
            .east(120)
            .level(20)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    let m_basher = s.checkpoint();
    s.hero(sb).attack(foe);
    s.advance(6.s());
    s.hero(sb).stop();
    // 25% chance over ~16+ attacks would proc with >99% probability if Basher worked.
    s.observe_damage_since(m_basher, foe)
        .by_item(ItemId::SKULL_BASHER)
        .assert_eq(0);
    s.observe(foe).stunned.assert_false();
}

#[test]
fn greater_bash_scepter_cascading_bash_hero_and_creep_collision() {
    // Aghanim's Scepter Greater Bash: knocked-back victim collides with enemy hero (100% GB dmg +
    // knockback + stun, victim takes +25% repeat GB dmg) and enemy creep (20% GB dmg).
    let (mut s, [sb, foe, behind_hero]) = TestServer::arena([
        Seat::rad(HeroId::SPIRIT_BREAKER)
            .level(18)
            .scepter()
            .learn(Ab::GREATER_BASH, 4)
            .learn(Ab::NETHER_STRIKE, 3),
        Seat::dire(HeroId::AXE).east(250).level(15),
        Seat::dire(HeroId::SVEN).east(80).level(15),
    ])
    .passive()
    .build();

    // Nether Strike teleports SB to east(314) and pushes Axe WEST through Sven at east(80).
    let m_hero = s.checkpoint();
    s.hero(sb)
        .cast_on(Ab::NETHER_STRIKE, foe)
        .until_effect(foe, Ef::GREATER_BASH_KNOCKBACK);
    s.hero(sb).stop();
    s.wait_effect_end(foe, Ef::GREATER_BASH_KNOCKBACK);
    s.advance(100.ms());

    // Sven collided: took Greater Bash damage and was pushed west of east(80).
    s.observe_damage_since(m_hero, behind_hero)
        .by_ability(Ab::GREATER_BASH)
        .assert_in(Interval::data(
            "Scepter cascading bash deals Greater Bash damage to collided hero (live act 87)",
            86..=88,
        ));
    s.observe(behind_hero).pos.assert_within(
        arena_east(-130),
        Interval::data(
            "Collided hero knocked west by cascading bash",
            fx(0)..=fx(180),
        ),
    );
    // Victim Axe took initial bash + 25% cascading repeat bash damage.
    s.observe_damage_since(m_hero, foe)
        .by_ability(Ab::GREATER_BASH)
        .assert_in(Interval::data(
            "Victim takes initial + 25% repeat Greater Bash damage on hero collision (live act 103)",
            102..=104,
        ));

    // Wait 3.5s for speed buffs to expire, then test creep collision (20% of Greater Bash damage).
    s.advance(3.5.s());
    s.hero(sb).refresh().at(arena_east(0));
    s.hero(foe).refresh().at(arena_east(250));
    s.hero(behind_hero).at(arena_offset(0, 600));
    let creep = s.spawn_demo_melee_creep(sb, Team::Dire, arena_east(120));
    s.unit(creep).hold();
    s.advance(100.ms());
    let m_creep = s.checkpoint();
    s.hero(sb)
        .cast_on(Ab::NETHER_STRIKE, foe)
        .until_effect(foe, Ef::GREATER_BASH_KNOCKBACK);
    s.hero(sb).stop();
    s.wait_effect_end(foe, Ef::GREATER_BASH_KNOCKBACK);
    s.advance(100.ms());
    // 20% GB damage to 0% MR creep.
    s.observe_damage_since(m_creep, creep)
        .by_ability(Ab::GREATER_BASH)
        .assert_in(Interval::data(
            "Scepter cascading bash deals 20% Greater Bash damage to collided creep (live act 24)",
            23..=25,
        ));
}

#[test]
fn planar_pocket_mr_redirects_spells_and_items_break_dist_and_death_cleanup() {
    // Aghanim's Shard Planar Pocket (L1, 30s CD, 100 mana, 6s dur, 700 range, 900 break distance):
    //   +50% multiplicative magic resistance on Spirit Breaker
    //   redirects enemy offensive spells (Sven Storm Bolt) & items (Lion Dagon 2) from pocketed ally
    //   (ally placed 420u away > 255+48=303u so redirected Storm Bolt AoE doesn't splash ally!)
    //   breaks tether beyond 900u, cleans up immediately on SB death.
    let (mut s, [sb, ally, enemy_sven, enemy_lion]) = TestServer::arena([
        Seat::rad(HeroId::SPIRIT_BREAKER)
            .offset(0, -120)
            .level(12)
            .shard(),
        Seat::rad(HeroId::CRYSTAL_MAIDEN).offset(0, 300).level(10),
        Seat::dire(HeroId::SVEN)
            .offset(200, 260)
            .level(7)
            .learn(Ab::STORM_BOLT, 4),
        Seat::dire(HeroId::LION)
            .offset(-250, 250)
            .level(18)
            .learn(Ab::FINGER_OF_DEATH, 3)
            .item("item_dagon_2"),
    ])
    .passive()
    .build();

    s.observe(sb).ability(Ab::PLANAR_POCKET).level.assert_eq(1);
    // L12 SB max mana = 471 -> 100 mana cost leaves 371.
    s.hero(sb).cast_on(Ab::PLANAR_POCKET, ally).until_cast();
    s.advance(100.ms());
    s.observe(sb).mana.assert_eq(371);
    s.observe(sb)
        .ability(Ab::PLANAR_POCKET)
        .cooldown
        .assert_in(Interval::data("Planar Pocket 30s CD", 29.6.s()..=30.s()));

    // Enemy Sven Storm Bolt on pocketed ally CM redirects to SB (0 dmg on CM at 420u > 255u AoE).
    let m_bolt = s.checkpoint();
    s.hero(enemy_sven)
        .cast_on(Ab::STORM_BOLT, ally)
        .until_damage_on(sb);
    s.observe_damage_since(m_bolt, ally)
        .by_ability(Ab::STORM_BOLT)
        .assert_eq(0);
    // R4 Storm Bolt = 320 Magical vs SB with +50% multiplicative MR (total ~64.5% MR -> ~114 dmg).
    s.observe_damage_since(m_bolt, sb)
        .by_ability(Ab::STORM_BOLT)
        .assert_in(Interval::data(
            "Redirected Storm Bolt reduced by Planar Pocket +50% multiplicative MR",
            108..=120,
        ));

    // Enemy Lion Dagon 2 on pocketed ally CM redirects to SB (0 dmg on CM).
    let m_dagon = s.checkpoint();
    s.hero(enemy_lion)
        .use_item_on(ItemId::DAGON_2, ally)
        .until_damage_on(sb);
    s.observe_damage_since(m_dagon, ally)
        .by_item(ItemId::DAGON_2)
        .assert_eq(0);
    s.observe_damage_since(m_dagon, sb)
        .by_item(ItemId::DAGON_2)
        .assert_in(Interval::data(
            "Redirected Dagon 2 (500 Magical) reduced by Planar Pocket +50% MR",
            170..=188,
        ));

    // Wait out Storm Bolt stun (1.8s) and Planar Pocket duration (6s) before next cast!
    s.advance(6.5.s());

    // Break distance on clear y=0 centerline: 750u (-350 -> +400) keeps redirect active,
    // 1000u (-350 -> +650 > 900u) breaks tether so Dagon 2 hits ally directly!
    s.hero(sb).refresh().at(arena_offset(-350, 0));
    s.hero(ally).refresh().at(arena_offset(0, 0));
    s.hero(enemy_lion).refresh().at(arena_offset(200, 0));
    s.advance(100.ms());
    s.hero(sb).cast_on(Ab::PLANAR_POCKET, ally).until_cast();
    s.advance(100.ms());
    s.hero(ally).at(arena_offset(400, 0));
    s.advance(200.ms());
    let m_keep = s.checkpoint();
    s.hero(enemy_lion)
        .use_item_on(ItemId::DAGON_2, ally)
        .until_damage_on(sb);
    s.observe_damage_since(m_keep, ally)
        .by_item(ItemId::DAGON_2)
        .assert_eq(0);
    s.observe_damage_since(m_keep, sb)
        .by_item(ItemId::DAGON_2)
        .assert_in(Interval::data(
            "At 750u <= 900u Planar Pocket still redirects Dagon 2 to SB",
            170..=188,
        ));

    s.hero(ally).at(arena_offset(650, 0));
    s.hero(enemy_lion).refresh().at(arena_offset(450, 0));
    s.advance(250.ms());
    let m_brk = s.checkpoint();
    s.hero(enemy_lion)
        .use_item_on(ItemId::DAGON_2, ally)
        .until_damage_on(ally);
    s.observe_damage_since(m_brk, sb)
        .by_item(ItemId::DAGON_2)
        .assert_eq(0);
    s.observe_damage_since(m_brk, ally)
        .by_item(ItemId::DAGON_2)
        .assert_in(Interval::data(
            "Beyond 900u tether breaks so Dagon 2 hits ally directly",
            320..=380,
        ));

    // Killing Spirit Breaker immediately cleans up Planar Pocket redirect on pocketed ally.
    s.hero(sb).refresh().at(arena_offset(0, -120));
    s.hero(ally).refresh().at(arena_offset(0, 280));
    s.hero(enemy_lion).refresh().at(arena_offset(-200, -120));
    s.advance(100.ms());
    s.hero(sb).set_pools(1, 100);
    s.advance(100.ms());
    s.hero(sb).cast_on(Ab::PLANAR_POCKET, ally).until_cast();
    s.advance(100.ms());
    s.hero(enemy_lion).cast_on(Ab::FINGER_OF_DEATH, sb);
    s.wait_death(sb);
    s.advance(100.ms());
    s.hero(enemy_lion).refresh().at(arena_offset(-200, 280));
    s.advance(100.ms());
    let m_dead = s.checkpoint();
    s.hero(enemy_lion)
        .use_item_on(ItemId::DAGON_2, ally)
        .until_damage_on(ally);
    s.observe_damage_since(m_dead, ally)
        .by_item(ItemId::DAGON_2)
        .assert_in(Interval::data(
            "After SB death Planar Pocket stops redirecting Dagon 2",
            320..=380,
        ));
}

#[test]
fn planar_pocket_redirects_enemy_ally_surge_and_ignores_unpocketed_shallow_grave() {
    // Planar Pocket cast on Radiant ally ignores enemy Dazzle Shallow Grave on un-pocketed Dark Seer;
    // Planar Pocket cast on ENEMY Dazzle redirects enemy Dark Seer Surge onto Spirit Breaker.
    let (mut s, [sb, ally, enemy_ds, enemy_dazzle]) = TestServer::arena([
        Seat::rad(HeroId::SPIRIT_BREAKER).level(12).shard(),
        Seat::rad(HeroId::CRYSTAL_MAIDEN).offset(0, 250).level(10),
        Seat::dire(HeroId::DARK_SEER)
            .east(400)
            .level(7)
            .learn(Ab::SURGE, 1),
        Seat::dire(HeroId::DAZZLE)
            .east(250)
            .level(7)
            .learn(Ab::SHALLOW_GRAVE, 4),
    ])
    .passive()
    .build();

    // Enemy Dazzle Shallow Grave on un-pocketed enemy Dark Seer must NOT redirect to SB.
    s.hero(sb).cast_on(Ab::PLANAR_POCKET, ally).until_cast();
    s.advance(100.ms());
    s.hero(enemy_dazzle)
        .cast_on(Ab::SHALLOW_GRAVE, enemy_ds)
        .until_effect(enemy_ds, Ef::SHALLOW_GRAVE);
    s.observe(sb).has_effect(Ef::SHALLOW_GRAVE).assert_false();

    // Casting Planar Pocket on ENEMY Dazzle: Dark Seer Surge on Dazzle redirects to SB!
    s.hero(sb).refresh();
    s.advance(100.ms());
    s.hero(sb)
        .cast_on(Ab::PLANAR_POCKET, enemy_dazzle)
        .until_cast();
    s.advance(100.ms());
    s.hero(enemy_ds)
        .cast_on(Ab::SURGE, enemy_dazzle)
        .until_cast();
    s.advance(100.ms());
    s.observe(sb).has_effect(Ef::DARK_SEER_SURGE).assert_true();
    s.observe(enemy_dazzle)
        .has_effect(Ef::DARK_SEER_SURGE)
        .assert_false();
}

#[test]
fn nether_strike_ranks_teleport_2x_scepter_3x_knockback_bkb_linkens_lotus_and_root() {
    // Nether Strike ranks 1-3:
    //   damage: 150 / 250 / 350 Magical (pierces BKB)
    //   mana: 125 / 150 / 175, CD: 75 / 55 / 35s, cast point: 1.0s, cast range: 700
    //   teleports SB to far side of target (+64u) and applies Greater Bash with 2x knockback
    //   (324u at R4 GB; 3x with Scepter), blocked by Linken's, reflected by Lotus, disabled by Root.
    let (mut s, [sb, foe, cm]) = TestServer::arena([
        Seat::rad(HeroId::SPIRIT_BREAKER)
            .level(18)
            .learn(Ab::GREATER_BASH, 4)
            .learn(Ab::NETHER_STRIKE, 1),
        Seat::dire(HeroId::AXE)
            .east(200)
            .level(1)
            .item("item_black_king_bar")
            .item("item_sphere")
            .item("item_lotus_orb"),
        Seat::dire(HeroId::CRYSTAL_MAIDEN)
            .offset(150, 150)
            .level(7)
            .learn(Ab::FROSTBITE, 4),
    ])
    .passive()
    .build();

    // Backpack Linken's Sphere for rank sweep.
    s.hero(foe).backpack(ItemId::LINKENS_SPHERE, 0);
    s.advance(100.ms());

    // Rank 1: 125 mana (L18 SB max mana 603 -> 478), 75s CD, 150 Magical -> 110 on L1 Axe.
    let m1 = s.checkpoint();
    s.hero(sb)
        .cast_on(Ab::NETHER_STRIKE, foe)
        .until_effect(foe, Ef::GREATER_BASH_KNOCKBACK);
    s.hero(sb).stop();
    s.observe(sb).mana.assert_eq(478);
    s.observe(sb)
        .ability(Ab::NETHER_STRIKE)
        .cooldown
        .assert_in(Interval::data("R1 Nether Strike 75s CD", 74.7.s()..=75.s()));
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::NETHER_STRIKE)
        .assert_eq(110);
    // Teleported to far side (east of foe's starting east(200)). How far beyond him Dota puts him
    // is `nether_strike_lands_clear_of_its_target`'s to hold.
    s.observe(sb).pos.assert_within(
        arena_east(272),
        Interval::data(
            "beyond the target, from hull to hull (48) to twice that (96)",
            fx(0)..=fx(24),
        ),
    );
    s.wait_effect_end(foe, Ef::GREATER_BASH_KNOCKBACK);
    // 2x R4 Greater Bash knockback = 2 * 162 = 324u west from east(200) -> east(-124).
    s.observe(foe).pos.assert_within(
        arena_east(-124),
        Interval::data(
            "R4 GB 2x Nether Strike knockback pushes 324u west",
            fx(0)..=fx(8),
        ),
    );

    // Rank 2: 150 mana (603 -> 453), 55s CD, 250 Magical -> 182 on L1 Axe.
    s.hero(sb)
        .learn(Ab::NETHER_STRIKE, 1)
        .refresh()
        .at(arena_east(0));
    s.hero(foe).refresh().at(arena_east(200));
    s.advance(100.ms());
    let m2 = s.checkpoint();
    s.hero(sb)
        .cast_on(Ab::NETHER_STRIKE, foe)
        .until_effect(foe, Ef::GREATER_BASH_KNOCKBACK);
    s.hero(sb).stop();
    s.observe(sb).mana.assert_eq(453);
    s.observe(sb)
        .ability(Ab::NETHER_STRIKE)
        .cooldown
        .assert_in(Interval::data("R2 Nether Strike 55s CD", 54.7.s()..=55.s()));
    s.observe_damage_since(m2, foe)
        .by_ability(Ab::NETHER_STRIKE)
        .assert_eq(182);
    s.wait_effect_end(foe, Ef::GREATER_BASH_KNOCKBACK);

    // Rank 3: 175 mana (603 -> 428), 35s CD, 350 Magical -> 255 on L1 Axe.
    s.hero(sb)
        .learn(Ab::NETHER_STRIKE, 1)
        .refresh()
        .at(arena_east(0));
    s.hero(foe).refresh().at(arena_east(200));
    s.advance(100.ms());
    let m3 = s.checkpoint();
    s.hero(sb)
        .cast_on(Ab::NETHER_STRIKE, foe)
        .until_effect(foe, Ef::GREATER_BASH_KNOCKBACK);
    s.hero(sb).stop();
    s.observe(sb).mana.assert_eq(428);
    s.observe(sb)
        .ability(Ab::NETHER_STRIKE)
        .cooldown
        .assert_in(Interval::data("R3 Nether Strike 35s CD", 34.7.s()..=35.s()));
    s.observe_damage_since(m3, foe)
        .by_ability(Ab::NETHER_STRIKE)
        .assert_eq(255);
    s.wait_effect_end(foe, Ef::GREATER_BASH_KNOCKBACK);

    // BKB pierce: stuns & deals BKB-reduced Magical damage (350 * 0.7275 * 0.40 = 101.85 -> 102).
    s.hero(sb).refresh().at(arena_east(0));
    s.hero(foe).refresh().at(arena_east(200));
    s.advance(100.ms());
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let m_bkb = s.checkpoint();
    s.hero(sb)
        .cast_on(Ab::NETHER_STRIKE, foe)
        .until_effect(foe, Ef::GREATER_BASH_KNOCKBACK);
    s.hero(sb).stop();
    s.observe(foe).stunned.assert_true();
    s.observe_damage_since(m_bkb, foe)
        .by_ability(Ab::NETHER_STRIKE)
        .assert_eq(102);
    s.advance(10.s());

    // Scepter 3x knockback: R4 (162 + 50 = 212) * 3 = 636u west from east(200) -> east(-436).
    s.hero(sb).scepter().refresh().at(arena_east(0));
    s.hero(foe).refresh().at(arena_east(200));
    s.advance(100.ms());
    s.hero(sb)
        .cast_on(Ab::NETHER_STRIKE, foe)
        .until_effect(foe, Ef::GREATER_BASH_KNOCKBACK);
    s.hero(sb).stop();
    s.wait_effect_end(foe, Ef::GREATER_BASH_KNOCKBACK);
    s.observe(foe).pos.assert_within(
        arena_east(-436),
        Interval::data(
            "Scepter R4 GB 3x Nether Strike knockback pushes 636u west",
            fx(0)..=fx(20),
        ),
    );

    // Lotus Orb reflects Nether Strike onto SB!
    s.hero(sb).refresh().at(arena_east(0));
    s.hero(foe).refresh().at(arena_east(300));
    s.advance(100.ms());
    s.hero(foe).use_item_on("item_lotus_orb", foe).until_cast();
    let m_lotus = s.checkpoint();
    s.hero(sb)
        .cast_on(Ab::NETHER_STRIKE, foe)
        .until_effect(foe, Ef::GREATER_BASH_KNOCKBACK);
    s.hero(sb).stop();
    s.advance(1.5.s());
    s.observe_damage_since(m_lotus, sb)
        .by_ability(Ab::NETHER_STRIKE)
        .assert_in(Interval::data(
            "Lotus Orb reflects R3 Nether Strike onto SB",
            240..=265,
        ));

    // Linken's Sphere blocks Nether Strike.
    s.hero(sb).refresh().at(arena_east(0));
    s.hero(foe)
        .unbackpack(ItemId::LINKENS_SPHERE, 2)
        .refresh()
        .at(arena_east(300));
    s.advance(6.5.s());
    let m_linkens = s.checkpoint();
    s.hero(sb).cast_on(Ab::NETHER_STRIKE, foe).until_cast();
    s.advance(200.ms());
    s.observe_damage_since(m_linkens, foe)
        .by_ability(Ab::NETHER_STRIKE)
        .assert_eq(0);
    s.observe(foe)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_in(Interval::data(
            "Linken's triggers 14s CD on Nether Strike",
            13.s()..=14.s(),
        ));

    // Root disables Nether Strike (hard-stopping check LAST).
    s.hero(sb).refresh().at(arena_east(0));
    s.hero(cm).refresh().at(arena_offset(150, 150));
    s.hero(cm).cast_on(Ab::FROSTBITE, sb).until_cast();
    s.advance(100.ms());
    s.hero(sb)
        .try_cast_on(Ab::NETHER_STRIKE, foe)
        .expect_any_rejected();
}

#[test]
fn nether_strike_kaya_and_sange_backpack_during_cast_point_spell_amp() {
    // R3 Nether Strike (350 Magical, 1.0s cast point) with Kaya & Sange (+10% spell amp)
    // backpacked at 0.3s into cast point -> reads spell amp dynamically at impact.
    let (mut s, [sb, foe]) = TestServer::arena([
        Seat::rad(HeroId::SPIRIT_BREAKER)
            .level(18)
            .learn(Ab::NETHER_STRIKE, 3)
            .item("item_kaya_and_sange"),
        Seat::dire(HeroId::AXE).east(300).level(1),
    ])
    .passive()
    .build();

    // Control: Kaya & Sange carried (350 * 1.10 * 0.7275 = 280.1 -> 281 in both engines).
    let m_carried = s.checkpoint();
    s.hero(sb)
        .cast_on(Ab::NETHER_STRIKE, foe)
        .until_damage_on(foe);
    s.hero(sb).stop();
    s.observe_damage_since(m_carried, foe)
        .by_ability(Ab::NETHER_STRIKE)
        .assert_eq(281);

    // Backpacked during 1.0s cast point -> unamped 255.
    s.hero(sb).refresh().at(arena_east(0));
    s.hero(foe).refresh().at(arena_east(300));
    s.advance(100.ms());
    let m_bp = s.checkpoint();
    s.hero(sb).cast_on(Ab::NETHER_STRIKE, foe);
    s.advance(300.ms());
    s.hero(sb).backpack(ItemId::KAYA_AND_SANGE, 0);
    s.advance(1.2.s());
    s.hero(sb).stop();
    s.observe_damage_since(m_bp, foe)
        .by_ability(Ab::NETHER_STRIKE)
        .assert_eq(255);
}

/// Nether Strike lands cleanly behind its target (past combined 48u hero hulls, zero overlap,
/// target unmoved) without pinning Source 2's internal +19u clear-space radial search padding.
#[test]
fn nether_strike_lands_clear_of_its_target() {
    let (mut s, [sb, foe]) = TestServer::arena([
        Seat::rad(HeroId::SPIRIT_BREAKER)
            .level(20)
            .learn(Ab::NETHER_STRIKE, 3),
        Seat::dire(HeroId::AXE).east(500).level(20),
    ])
    .passive()
    .build();
    let start = s.checkpoint();
    s.hero(sb)
        .cast_on(Ab::NETHER_STRIKE, foe)
        .until_damage_on(foe);
    // Control: the strike hits, and without Greater Bash its target stays where it was.
    s.observe_damage_since(start, foe)
        .by_ability(Ab::NETHER_STRIKE)
        .assert_eq(242);
    s.observe(foe).pos.assert_eq(arena_east(500));
    s.observe(sb).pos.assert_outside(arena_east(500), fx(50));
    s.observe(sb).pos.assert_within(
        arena_east(575),
        Interval::data("clear behind Axe (64..=84u past target)", fx(0)..=fx(20)),
    );
}

#[test]
fn cascading_bash_goes_on_from_the_hero_it_hit() {
    // Dota 7029: Axe is driven west into Lina, and she into Lion 200 units from her in the same
    // tick: 85 to Lion, and 21 to Lina for having hit him.
    let (mut s, [sb, axe, lina, lion]) = TestServer::arena([
        Seat::rad(HeroId::SPIRIT_BREAKER)
            .level(20)
            .skills(&[(Ab::NETHER_STRIKE, 3), (Ab::GREATER_BASH, 4)])
            .scepter(),
        Seat::dire(HeroId::AXE).east(700).level(20),
        Seat::dire(HeroId::LINA).east(450).level(20),
        Seat::dire(HeroId::LION).east(250).level(20),
    ])
    .passive()
    .build();
    let start = s.checkpoint();
    s.hero(sb)
        .cast_on(Ab::NETHER_STRIKE, axe)
        .until_damage_on(axe);
    s.hero(sb).hold();
    s.advance(1.s());
    // Control: Axe hit Lina, 80 for the bash and a quarter more for that.
    s.observe_damage_since(start, axe)
        .by_ability(Ab::GREATER_BASH)
        .assert_in(Interval::data("80 + 22", 101..=103));
    s.observe(lina).stunned.assert_true();
    s.observe_damage_since(start, lion)
        .by_ability(Ab::GREATER_BASH)
        .assert_in(Interval::data(
            "36% of his speed, 8% up by the first bash (live act 85)",
            84..=86,
        ));
}

#[test]
fn cascading_bash_reaches_to_the_hull_of_who_stands_beside_the_way() {
    // Dota 7029: Axe, driven past her, bashes Lina from 200 units beside his way and not from 215:
    // `cascading_bashes_hero_hitbox` 185 and the 24 of her hull.
    let (mut s, [sb, axe, lina]) = TestServer::arena([
        Seat::rad(HeroId::SPIRIT_BREAKER)
            .level(20)
            .skills(&[(Ab::NETHER_STRIKE, 3), (Ab::GREATER_BASH, 4)])
            .scepter(),
        Seat::dire(HeroId::AXE).east(700).level(20),
        Seat::dire(HeroId::LINA).offset(400, 175).level(20),
    ])
    .passive()
    .build();
    // Control: 175 beside his way she is bashed in both.
    for beside in [175, 200] {
        s.hero(sb).refresh_hero(true, true).at(arena_east(0));
        s.hero(axe).refresh_hero(true, true).at(arena_east(700));
        s.hero(lina)
            .refresh_hero(true, true)
            .at(arena_offset(400, beside));
        s.advance(100.ms());
        let start = s.checkpoint();
        s.hero(sb)
            .cast_on(Ab::NETHER_STRIKE, axe)
            .until_damage_on(axe);
        s.hero(sb).hold();
        s.advance(1.s());
        s.observe_damage_since(start, lina)
            .by_ability(Ab::GREATER_BASH)
            .assert_in(Interval::data(
                "36% of his speed, 8% up by the first bash (live act 77)",
                76..=78,
            ));
        s.advance(3.s());
    }
}

/// Live Dota 7029: Nether Strike carries `AbilityCastRangeBuffer = 500` on top of its `700` cast
/// range (`1200 u` total), so a target that starts at `650 u` and moves to `1050 u` during the
/// `1.0 s` cast point is still struck.
#[test]
fn nether_strike_completes_within_500u_cast_range_buffer() {
    let (mut s, [sb, foe]) = TestServer::arena([
        Seat::rad(HeroId::SPIRIT_BREAKER)
            .level(18)
            .skills(&[(Ab::GREATER_BASH, 4), (Ab::NETHER_STRIKE, 3)]),
        Seat::dire(HeroId::AXE)
            .east(650)
            .level(15)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // Control: at 900u (within 700 + 250 = 950u), Nether Strike completes in both engines.
    let m_ctrl = s.checkpoint();
    s.hero(sb).cast_on(Ab::NETHER_STRIKE, foe);
    s.advance(300.ms());
    s.hero(foe).at(arena_east(900));
    s.advance(1.0.s());
    s.hero(sb).stop();
    s.observe_damage_since(m_ctrl, foe)
        .by_ability(Ab::NETHER_STRIKE)
        .assert_in(Interval::data(
            "Control: Nether Strike lands at 900u",
            240..=260,
        ));

    // At 1050u (past 950u, inside 700 + 500 = 1200u): live Dota 7029 still completes Nether Strike!
    s.advance(2.5.s());
    s.hero(sb).refresh_hero(true, true).at(arena_east(0));
    s.hero(foe).refresh_hero(true, true).at(arena_east(650));
    s.advance(100.ms());
    let m_buf = s.checkpoint();
    s.hero(sb).cast_on(Ab::NETHER_STRIKE, foe);
    s.advance(300.ms());
    s.hero(foe).at(arena_east(1050));
    s.advance(1.0.s());
    s.hero(sb).stop();
    s.observe_damage_since(m_buf, foe)
        .by_ability(Ab::NETHER_STRIKE)
        .assert_in(Interval::data(
            "Nether Strike completes at 1050u within 500u cast range buffer",
            240..=260,
        ));
}

/// Live Dota 7029: Aghanim's Scepter cascading bash knocks the collided enemy hero away from the
/// colliding victim's position, not away from Spirit Breaker's position.
#[test]
fn cascading_bash_knocks_collided_hero_away_from_victim_not_spirit_breaker() {
    // Spirit Breaker at (0, 0) Nether Strikes Axe at (400, 0) (SB teleports to ~east(483, 0) and
    // pushes Axe west). Lion stands at (550, 80): vector from Axe(400, 0) -> Lion(550, 80) is
    // (+150, +80) (~28 deg -> lands around (711, 173)), whereas away from SB(464, 0) -> Lion(550, 80)
    // is (+86, +80) (~43 deg -> lands around (705, 224), >40u further north!).
    let (mut s, [sb, axe, lion]) = TestServer::arena([
        Seat::rad(HeroId::SPIRIT_BREAKER)
            .level(20)
            .skills(&[(Ab::GREATER_BASH, 4), (Ab::NETHER_STRIKE, 3)])
            .scepter(),
        Seat::dire(HeroId::AXE)
            .east(400)
            .level(20)
            .item(ItemId::HEART),
        Seat::dire(HeroId::LION)
            .offset(550, 80)
            .level(20)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    let m = s.checkpoint();
    s.hero(sb)
        .cast_on(Ab::NETHER_STRIKE, axe)
        .until_effect(axe, Ef::GREATER_BASH_KNOCKBACK);
    s.hero(sb).stop();
    s.advance(1.0.s());

    // Control: cascading bash hits Lion in both engines.
    s.observe_damage_since(m, lion)
        .by_ability(Ab::GREATER_BASH)
        .assert_in(Interval::data("Control: cascading bash hits Lion", 65..=90));
    // Away from Axe(400, 0): lands near (746, 161), NOT near (705, 224) (75u further northwest).
    s.observe(lion).pos.assert_within(
        arena_offset(746, 161),
        Interval::data(
            "Collided Lion knocked away from victim Axe (~746, 161), not SB (~705, 224)",
            fx(0)..=fx(20),
        ),
    );
}

/// Live Dota 7029: Planar Pocket on a BKB'd Spirit Breaker still redirects an enemy's non-piercing
/// spell (Lion Hex) onto Spirit Breaker, spending Hex's cooldown while hexing neither hero; and
/// Linken's Sphere on Spirit Breaker blocks a redirected Hex.
#[test]
fn planar_pocket_on_bkb_and_linkens_spirit_breaker_absorbs_redirected_hex() {
    let (mut s, [sb, ally, lion]) = TestServer::arena([
        Seat::rad(HeroId::SPIRIT_BREAKER)
            .level(12)
            .shard()
            .item(ItemId::LINKENS_SPHERE)
            .item("item_black_king_bar"),
        Seat::rad(HeroId::SVEN).offset(0, 300).level(10),
        Seat::dire(HeroId::LION)
            .offset(250, 250)
            .level(10)
            .learn(Ab::HEX, 4),
    ])
    .passive()
    .build();

    // 1. Control: redirected Hex pops Linken's Sphere on Spirit Breaker (neither hexed, 14s CD).
    s.hero(sb).cast_on(Ab::PLANAR_POCKET, ally).until_cast();
    s.advance(100.ms());
    s.hero(lion).cast_on(Ab::HEX, ally).until_cast();
    s.advance(150.ms());
    s.observe(sb).hexed.assert_false();
    s.observe(ally).hexed.assert_false();
    s.observe(sb)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_in(Interval::data(
            "Redirected Hex pops SB Linken's",
            12.5.s()..=14.s(),
        ));

    // 2. With Linken's backpacked and BKB active on SB: enemy Lion casts Hex on pocketed ally ->
    //    redirected onto BKB'd SB, spending Hex's 12s CD while hexing neither hero!
    s.advance(6.5.s());
    s.hero(sb)
        .backpack(ItemId::LINKENS_SPHERE, 0)
        .refresh_hero(true, true);
    s.hero(lion).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(sb).cast_on(Ab::PLANAR_POCKET, ally).until_cast();
    s.hero(sb).use_item("item_black_king_bar").until_cast();
    s.advance(100.ms());
    s.hero(lion).cast_on(Ab::HEX, ally).until_cast();
    s.advance(150.ms());
    s.observe(sb).hexed.assert_false();
    s.observe(ally).hexed.assert_false();
    s.observe(lion)
        .ability(Ab::HEX)
        .cooldown
        .assert_in(Interval::data(
            "Redirected Hex spent on BKB'd SB (12s CD)",
            11.s()..=12.s(),
        ));
}

/// Live Dota 7029: when Spirit Breaker puts Planar Pocket on an enemy hero, enemy Abaddon's Mist
/// Coil on that hero redirects onto Spirit Breaker as hostile damage, while enemy Abaddon's
/// Aphotic Shield spends its cooldown without shielding either hero.
#[test]
fn planar_pocket_on_enemy_redirects_mist_coil_and_absorbs_aphotic_shield_cd() {
    let (mut s, [sb, d_aba, d_axe]) = TestServer::arena([
        Seat::rad(HeroId::SPIRIT_BREAKER).level(12).shard(),
        Seat::dire(HeroId::ABADDON)
            .east(200)
            .level(18)
            .skills(&[(Ab::MIST_COIL, 4), (Ab::APHOTIC_SHIELD, 4)]),
        Seat::dire(HeroId::AXE).east(350).level(10),
    ])
    .passive()
    .build();

    s.hero(sb).cast_on(Ab::PLANAR_POCKET, d_axe).until_cast();
    s.advance(100.ms());

    // 1. Control: Dire Abaddon Mist Coil aimed at pocketed Dire Axe redirects and damages Radiant SB
    //    (320 Magical reduced by Planar Pocket +50% MR -> ~114).
    let m_coil = s.checkpoint();
    s.hero(d_aba).cast_on(Ab::MIST_COIL, d_axe).until_cast();
    s.advance(600.ms());
    s.observe_damage_since(m_coil, sb)
        .by_ability(Ab::MIST_COIL)
        .assert_in(Interval::data(
            "Redirected enemy Mist Coil damages Radiant SB (~114)",
            106..=122,
        ));

    // 2. Dire Abaddon Aphotic Shield aimed at pocketed Dire Axe spends its 7s CD without shielding
    //    either Spirit Breaker or Axe!
    s.hero(d_aba).cast_on(Ab::APHOTIC_SHIELD, d_axe);
    s.advance(800.ms());
    s.observe(sb).has_effect(Ef::APHOTIC_SHIELD).assert_false();
    s.observe(d_axe)
        .has_effect(Ef::APHOTIC_SHIELD)
        .assert_false();
    s.observe(d_aba)
        .ability(Ab::APHOTIC_SHIELD)
        .cooldown
        .assert_in(Interval::data(
            "Redirected ally-only Aphotic Shield spends 7s CD",
            5.8.s()..=7.s(),
        ));
}

/// Live Dota 7029: Nether Strike still triggers Greater Bash (stun + damage) while Spirit Breaker
/// is Broken.
#[test]
fn nether_strike_still_applies_greater_bash_while_broken() {
    let (mut s, [sb, foe]) = TestServer::arena([
        Seat::rad(HeroId::SPIRIT_BREAKER)
            .level(18)
            .skills(&[(Ab::GREATER_BASH, 4), (Ab::NETHER_STRIKE, 3)]),
        Seat::dire(HeroId::AXE)
            .east(300)
            .level(15)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    s.hero(sb).break_passives(5.s());
    s.advance(100.ms());
    s.observe(sb).broken.assert_true();
    let m = s.checkpoint();
    s.hero(sb)
        .cast_on(Ab::NETHER_STRIKE, foe)
        .until_damage_on(foe);
    s.hero(sb).stop();
    s.advance(100.ms());
    s.observe(foe).stunned.assert_true();
    s.observe_damage_since(m, foe)
        .by_ability(Ab::GREATER_BASH)
        .assert_in(Interval::data(
            "Nether Strike still triggers Greater Bash while Broken",
            65..=90,
        ));
}

#[test]
fn cascading_bash_four_hero_line_hits_each_hero_once() {
    let (mut s, [sb, axe, lina, lion, sven]) = TestServer::arena([
        Seat::rad(HeroId::SPIRIT_BREAKER)
            .level(20)
            .skills(&[(Ab::NETHER_STRIKE, 3), (Ab::GREATER_BASH, 4)])
            .scepter(),
        Seat::dire(HeroId::AXE)
            .east(700)
            .level(20)
            .item(ItemId::HEART),
        Seat::dire(HeroId::LINA)
            .east(500)
            .level(20)
            .item(ItemId::HEART),
        Seat::dire(HeroId::LION)
            .east(300)
            .level(20)
            .item(ItemId::HEART),
        Seat::dire(HeroId::SVEN)
            .east(100)
            .level(20)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    let start = s.checkpoint();
    s.hero(sb)
        .cast_on(Ab::NETHER_STRIKE, axe)
        .until_damage_on(axe);
    s.hero(sb).hold();
    // Advance well past both the 0.5s knockback and the 0.6s cascading cooldown.
    s.advance(2.5.s());

    // Every hero in the 4-hero line must be bashed once; no earlier hero may be re-bashed.
    for (name, victim, expected) in [
        ("Axe (initial + 25% cascade)", axe, 90..=125),
        ("Lina (cascade + 25% cascade)", lina, 90..=130),
        ("Lion (cascade + 25% cascade)", lion, 90..=130),
        ("Sven (final cascade only)", sven, 70..=105),
    ] {
        s.observe_damage_since(start, victim)
            .by_ability(Ab::GREATER_BASH)
            .assert_in(Interval::data(name, expected));
    }
}
