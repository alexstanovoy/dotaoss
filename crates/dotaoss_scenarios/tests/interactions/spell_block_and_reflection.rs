//! Cross-entity spell block and reflection: Lotus Orb, Linken's Sphere, and Counterspell.

use dotaoss_proto::AbilityId as Ab;
use dotaoss_proto::AbilityId;
use dotaoss_proto::EffectId;
use dotaoss_proto::Fixed;
use dotaoss_proto::HeroId;
use dotaoss_proto::ItemId;
use dotaoss_proto::RejectReason;
use dotaoss_proto::StatusFlags;
use dotaoss_proto::TalentSlot;
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::ab_key as ab;
use dotaoss_scenarios::helpers::arena_all;
use dotaoss_scenarios::helpers::hero_key as hero;
use dotaoss_testkit::ARENA_EAST;
use dotaoss_testkit::ARENA_WEST as ARENA;
use dotaoss_testkit::ARENA_WEST;
use dotaoss_testkit::DurationExt;
use dotaoss_testkit::Seat;
use dotaoss_testkit::SeatHandle;
use dotaoss_testkit::TestServer;
use dotaoss_testkit::arena_east as east;
use dotaoss_testkit::arena_east;
use dotaoss_testkit::item;

/// Known Dota 7.42a bug: Echo Shell (Lotus Orb) reflects Terrorblade's Sunder back onto him although
/// he is debuff-immune (Black King Bar), so Dota 7.42a swaps the health back and leaves Terrorblade
/// at full health. Patch 7.33c rules a debuff-immune unit out as a target of the reflected spell.
/// `DotaOSS` enforces that rule: the reflected Sunder finds no valid target, only the original swap is
/// settled and Terrorblade keeps the low health he took from the Axe.
#[test]
fn dota_bug_echo_shell_sunder_respects_debuff_immunity() {
    let (mut s, [terrorblade, axe]) = TestServer::arena([
        Seat::rad(HeroId::TERRORBLADE)
            .level(18)
            .learn(Ab::SUNDER, 3)
            .item("item_black_king_bar")
            .passive(),
        Seat::dire(HeroId::AXE)
            .east(220)
            .level(18)
            .hp(400)
            .item("item_lotus_orb")
            .passive(),
    ])
    .build();
    s.hero(terrorblade)
        .use_item("item_black_king_bar")
        .until_cast();
    s.hero(axe).use_item_on("item_lotus_orb", axe).until_cast();
    s.hero(terrorblade).cast_on(Ab::SUNDER, axe).until_cast();
    s.advance(450.ms());
    s.observe(terrorblade).debuff_immune.assert_true();
    s.observe(axe)
        .hp
        .assert_gt(s.observe(axe).max_hp.value() / 2);
    s.observe(terrorblade)
        .hp
        .expect_dota_bug(
            "dota-742a-echo-shell-sunder-debuff-immunity",
            "Echo Shell applies Sunder to a debuff-immune enemy and changes the original swap",
        )
        .assert_lt(s.observe(terrorblade).max_hp.value() / 2);
}

/// [Track 1 / Hunter #7] Lion Finger of Death reflected by Counterspell grants Finger Punch to Lion, not AM.
///
/// - Dota `7.42a`: Lion gets Finger Punch (+30 MS -> 320), Anti-Mage stays at 315 MS.
/// - `DotaOSS`: blocks Lion's cast before granting buff and runs `cast_finger_of_death` as AM, giving
///   Finger Punch to AM (345 MS) instead of Lion (290 MS).
/// - Root cause: `crates/dotaoss_server/src/game/systems/lion.rs:451-466` + `spell_shields.rs:248`.
#[test]
fn dotaoss_bug_lion_finger_of_death_counterspell_finger_punch_owner() {
    let (mut s, [am, lion]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_antimage"))
            .level(18)
            .learn(ab("antimage_counterspell"), 4)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_lion"))
            .east(300)
            .level(18)
            .learn(ab("lion_finger_of_death"), 3)
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    let am_hp0 = s.observe(am).hp;
    let lion_hp0 = s.observe(lion).hp;
    s.hero(am).cast(ab("antimage_counterspell"));
    s.advance(0.2.s());
    // The reflected Finger lands after Lion's turn, its 0.3 s cast point and its 0.25 s delay.
    s.hero(lion).cast_on(ab("lion_finger_of_death"), am);
    s.wait_for_damage_on(am, lion, 2.s());

    (am_hp0 - s.observe(am).hp).assert_eq(0);
    (lion_hp0 - s.observe(lion).hp).assert_gt(400);
    s.observe(am).move_speed.assert_eq(Fixed::from_int(315));
    s.observe(lion).move_speed.assert_eq(Fixed::from_int(320));
}

/// Tidehunter unit-targeted Gush hitting an Echo Shell target reflects Gush back onto Tidehunter
/// (Dota 7.42a build 6997).
#[test]
fn dotaoss_bug_tidehunter_gush_reflected_by_lotus_orb() {
    let (mut s, [tide, axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_tidehunter"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("tidehunter_gush"), 4)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(300)
            .level(18)
            .item("item_lotus_orb")
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(axe).use_item_on(item("item_lotus_orb"), axe);
    s.advance(0.2.s());
    s.hero(tide).cast_on(ab("tidehunter_gush"), axe);
    s.advance(0.8.s());

    // Dota 7.42a: reflected Gush slows Tidehunter by 40% (~180 MS vs 300 MS).
    // DotaOSS never reflects Gush (Tidehunter stays at 300 MS).
    s.observe(tide).move_speed.assert_eq(Fixed::from_int(180));
}

/// [Track 2 / Run #1 C0077] Juggernaut Omnislash is reflected by Lotus Orb.
///
/// - Dota `7.42a`: casting Omnislash on a Lotus-Orbed target reflects Omnislash, putting the target
///   into invulnerable Omnislash (`invulnerable == true`).
/// - `DotaOSS`: `cast_omnislash` ignores Lotus Orb reflection completely.
/// - Root cause: `crates/dotaoss_core/src/heroes/juggernaut/definition.rs:39` + `juggernaut.rs:234`.
#[test]
fn dotaoss_bug_juggernaut_omnislash_reflected_by_lotus_orb() {
    let (mut s, [jugg, ds]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_juggernaut"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("juggernaut_omni_slash"), 2)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_dark_seer"))
            .east(300)
            .level(18)
            .item("item_lotus_orb")
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(ds).use_item_on(item("item_lotus_orb"), ds);
    s.advance(0.2.s());
    s.hero(jugg).cast_on(ab("juggernaut_omni_slash"), ds);
    s.advance(0.6.s());

    // Dota 7.42a: reflected Omnislash makes Dark Seer invulnerable; DotaOSS leaves invulnerable == false.
    s.observe(ds).invulnerable.assert_true();
}

/// Linken's Sphere blocks Omnislash's initial slash without cancelling Juggernaut's Omnislash (Dota 7.42a build 6997).
#[test]
fn dotaoss_bug_juggernaut_omnislash_continues_after_linkens_block() {
    let (mut s, [jugg, mirana]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_juggernaut"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("juggernaut_omni_slash"), 2)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_mirana"))
            .east(300)
            .level(18)
            .item("item_sphere")
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(jugg).cast_on(ab("juggernaut_omni_slash"), mirana);
    s.advance(0.6.s());

    // Dota 7.42a: Juggernaut is still invulnerable inside Omnislash; DotaOSS cancels the cast.
    s.observe(jugg).invulnerable.assert_true();
}

/// [Track 2 / Run #1 C0230] Lotus Orb reflected projectile drops original caster's Scepter upgrade at impact.
///
/// - Dota `7.42a`: when Scepter Venomancer casts Noxious Plague on a non-Scepter Lotus Orb target,
///   the reflected Noxious Plague inherits Venomancer's Scepter `-20%` Magic Resistance debuff
///   (`0.324 -> 0.188` MR), amplifying follow-up Laguna Blade damage (~560 dmg vs ~466 without -20% MR).
/// - `DotaOSS`: `spell_shields.rs:247-249` clears `item_wave_c.reflect_source = None` immediately after
///   launching the reflected projectile; when `venomancer.rs:416` reads `mres_reduce` at projectile
///   impact, `has_scepter(reflector)` returns `false`, dropping the `-20%` MR reduction completely.
/// - Root cause: `crates/dotaoss_server/src/game/systems/item_runtime/spell_shields.rs:247-249` + `venomancer.rs:416`.
#[test]
fn dotaoss_bug_lotus_orb_reflected_projectile_drops_caster_scepter() {
    let (mut s, [veno, alch, lina]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_venomancer"))
            .at(ARENA_WEST)
            .level(22)
            .learn(ab("venomancer_noxious_plague"), 1)
            .scepter()
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_alchemist"))
            .east(350)
            .level(14)
            .item("item_lotus_orb")
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_lina"))
            .east(450)
            .level(18)
            .learn(ab("lina_laguna_blade"), 3)
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(alch).use_item_on(item("item_lotus_orb"), alch);
    s.advance(0.2.s());
    s.hero(veno).cast_on(ab("venomancer_noxious_plague"), alch);
    // Wait 1.2s so the reflected Noxious Plague projectile has landed in both DotaOSS and Dota.
    s.advance(1.2.s());
    let before_lb = s.checkpoint();
    // Laguna Blade lands after Lina turns, her 0.3 s cast point and the 0.25 s damage delay.
    s.hero(lina)
        .cast_on(ab("lina_laguna_blade"), veno)
        .until_hit_on(veno);

    // Dota 7.42a: Scepter -20% MR drops Venomancer's magic resistance, so level-3 Laguna Blade
    // (690) lands for more than 530; DotaOSS omits the reduction (MR stays ~0.324).
    s.observe_damage_since(before_lb, veno)
        .by_ability(ab("lina_laguna_blade"))
        .assert_gt(530);
}

/// Cast-time Lotus Orb reflection must execute BEFORE the original spell's effect.
///
/// - Dota `7.42a`: When Vengeful Spirit casts Nether Swap on Lotus-Orbed Axe, Axe's reflected
///   Nether Swap runs first (granting Axe a 450 barrier and dealing ~313 dmg to unshielded VS ->
///   VS HP ~1190/1500), and then VS's Nether Swap hits Axe's barrier (0 dmg to Axe). The same
///   inverted order also affects Chaos Knight Reality Rift, OD Astral Imprisonment, PA Phantom
///   Strike, and Riki Blink Strike.
/// - `DotaOSS`: `cast.rs:447-449` runs `reflect_ability` AFTER the original spell finishes, so VS
///   already has her barrier when Axe reflects and VS takes 0 damage (~1500/1500 HP).
/// - Root cause: `crates/dotaoss_server/src/game/systems/cast.rs:447-449`.
/// - Bug class: Spell reflection execution ordering (cast-time Lotus Orb).
#[test]
fn dotaoss_bug_cast_lotus_reflection_executes_after_original_spell() {
    let (mut s, [vs, axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_vengefulspirit"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("vengefulspirit_nether_swap"), 3)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(450)
            .level(18)
            .item("item_lotus_orb")
            .held(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(axe).use_item_on(item("item_lotus_orb"), axe);
    s.advance(0.1.s());
    s.hero(axe).hold();
    s.advance(0.1.s());
    s.hero(vs).cast_on(ab("vengefulspirit_nether_swap"), axe);
    s.advance(0.8.s());

    s.observe(vs).hp.assert_le(1300);
}

/// Gyrocopter Homing Missile impact must be reflected by Lotus Orb.
///
/// - Dota `7.42a`: When Homing Missile hits a target protected by Echo Shell, Lotus Orb reflects
///   a Homing Missile back at Gyrocopter, stunning him and dealing ~243 dmg (HP ~1243/1480).
/// - `DotaOSS`: `tick_homing_missiles` only checks `try_spell_block` (Linken's) and omits Lotus Orb
///   reflection, leaving Gyrocopter unstunned at full HP (1480/1480).
/// - Root cause: `crates/dotaoss_server/src/game/systems/gyrocopter.rs:367`.
/// - Bug class: Missing Lotus Orb reflection on impact projectile.
#[test]
fn dotaoss_bug_gyrocopter_homing_missile_not_reflected_by_lotus_orb() {
    let (mut s, [gyro, axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_gyrocopter"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("gyrocopter_homing_missile"), 4)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(400)
            .level(18)
            .item("item_lotus_orb")
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(gyro).cast_on(ab("gyrocopter_homing_missile"), axe);
    s.advance(2.0.s());
    s.hero(axe).use_item_on(item("item_lotus_orb"), axe);
    s.advance(4.5.s());

    let obs = s.observe(gyro);
    obs.stunned.assert_true();
    obs.hp.assert_le(1350);
}

/// Tusk Snowball hitting a Lotus-Orbed target must still deal Snowball damage to the reflector.
///
/// - Dota `7.42a`: When Tusk's Snowball impacts Lotus-Orbed Axe, Axe takes Snowball damage (~181
///   dmg -> HP ~1622/1780) even as Axe reflects Snowball.
/// - `DotaOSS`: `hit_snowball_targets` reflects Snowball first, immediately turning Axe invulnerable
///   inside his reflected Snowball before `push_spell_hit` runs, dealing 0 damage (1780/1780).
/// - Root cause: `crates/dotaoss_server/src/game/systems/tusk.rs:776-785`.
/// - Bug class: Spell reflection vs impact damage ordering.
#[test]
fn dotaoss_bug_tusk_snowball_lotus_reflection_negates_incoming_damage() {
    let (mut s, [tusk, axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_tusk"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("tusk_snowball"), 4)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(350)
            .level(18)
            .item("item_lotus_orb")
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(tusk).cast_on(ab("tusk_snowball"), axe);
    s.advance(0.3.s());
    s.hero(axe).use_item_on(item("item_lotus_orb"), axe);
    s.hero(tusk).cast(ab("tusk_launch_snowball"));
    s.advance(1.5.s());

    s.observe(axe).hp.assert_le(1700);
}

/// Huskar Life Break must trigger Lotus Orb reflection on impact, not at cast time.
///
/// - Dota `7.42a`: Life Break reflects on impact, so Huskar leaps all the way to Axe (`~(8371, 5007)`)
///   while Axe stays near his starting position (`~(8429, 5007)`), and Huskar takes ~951 dmg
///   (`~829/1780`) while Axe takes ~606 dmg (`~1174/1780`).
/// - `DotaOSS`: `LIFE_BREAK` is declared with `BlockTiming::Cast`, so Axe reflects Life Break at cast
///   time and leaps west to collide with Huskar at the midpoint (`~(8200, 5003)` / `~(8280, 5005)`),
///   inverting damage totals as well (Huskar `~1141`, Axe `~877`).
/// - Root cause: `crates/dotaoss_core/src/heroes/huskar/definition.rs:19` (`BlockTiming::Cast`) and
///   `crates/dotaoss_server/src/game/systems/huskar.rs:610-635`.
/// - Bug class: Spell block/reflection timing (BlockTiming::Cast vs Impact).
#[test]
fn dotaoss_bug_huskar_life_break_reflects_on_cast_instead_of_impact() {
    let (mut s, [huskar, axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_huskar"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("huskar_life_break"), 3)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(450)
            .level(18)
            .item("item_lotus_orb")
            .held(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(axe).use_item_on(item("item_lotus_orb"), axe);
    s.advance(0.1.s());
    s.hero(axe).hold();
    s.advance(0.1.s());
    s.hero(huskar)
        .cast_on(ab("huskar_life_break"), axe)
        .until_cast();
    // 1200 / 30 = 40 per tick. Five ticks into the charge the original
    // cannot have reached the target 450 away. A reflected jump has not begun.
    s.advance(166.ms());
    s.observe(axe).pos.assert_eq(arena_east(450));
    s.advance(600.ms());
    // Both finish at the target end, inside one impact radius of the cast target.
    s.observe(huskar).pos.assert_within(
        arena_east(450),
        dotaoss_testkit::Interval::data(
            "Life Break impact radius",
            Fixed::ZERO..=Fixed::from_int(128),
        ),
    );
    s.observe(axe).pos.assert_within(
        arena_east(450),
        dotaoss_testkit::Interval::data(
            "Life Break target clearance",
            Fixed::ZERO..=Fixed::from_int(48),
        ),
    );
}

/// Lotus-reflected Oracle Fortune's End must channel rather than releasing at 0s.
///
/// - Dota `7.42a`: When Axe reflects Fortune's End via Lotus Orb, Axe channels Fortune's End so
///   the resulting long root is still active on Oracle 3.5s after Oracle stops channeling.
/// - `DotaOSS`: `fortunes_end_begins` explicitly releases immediately when `item_wave_c.reflecting`
///   is set, firing a minimum 0.5s root that expires long before 3.5s (`rooted=false`).
/// - Root cause: `crates/dotaoss_server/src/game/systems/oracle.rs:197-199`.
/// - Bug class: Reflected channeled ability immediate release.
#[test]
fn dotaoss_bug_oracle_fortunes_end_lotus_reflection_cancels_channel_immediately() {
    let (mut s, [oracle, axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_oracle"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("oracle_fortunes_end"), 4)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(350)
            .level(18)
            .item("item_lotus_orb")
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(axe).use_item_on(item("item_lotus_orb"), axe);
    s.advance(0.2.s());
    s.hero(oracle).cast_on(ab("oracle_fortunes_end"), axe);
    s.advance(0.4.s());
    s.hero(oracle).stop();
    s.advance(3.5.s());

    s.observe(oracle).rooted.assert_true();
}

/// Lotus-reflected Shadow Shaman Shackles must deal periodic damage, not only stun.
///
/// - Dota `7.42a`: Reflected Shackles both stuns and damages Shadow Shaman (~60 dmg over 1.5s ->
///   HP ~1332/1380).
/// - `DotaOSS`: `shackles_begins` guards pushing `ShacklesLink` with `if !self.item_wave_c.reflecting`,
///   so reflected Shackles deals 0 damage (HP stays 1380/1380).
/// - Root cause: `crates/dotaoss_server/src/game/systems/shadow_shaman.rs:231-235`.
/// - Bug class: Reflected channeled ability damage link omitted.
#[test]
fn dotaoss_bug_shadow_shaman_shackles_lotus_reflection_deals_zero_damage() {
    let (mut s, [ss, axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_shadow_shaman"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("shadow_shaman_shackles"), 4)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(350)
            .level(18)
            .item("item_lotus_orb")
            .held(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(axe).use_item_on(item("item_lotus_orb"), axe);
    s.advance(0.1.s());
    s.hero(axe).hold();
    s.advance(0.1.s());
    s.hero(ss).cast_on(ab("shadow_shaman_shackles"), axe);
    s.advance(1.5.s());

    let obs = s.observe(ss);
    obs.stunned.assert_true();
    obs.hp.assert_le(1360);
}

/// Lotus-reflected channeled spells (e.g. Lion Mana Drain) must tick their channel on the reflector.
///
/// - Dota `7.42a`: When Axe reflects Lion's Mana Drain via Lotus Orb, Axe actively channels Mana
///   Drain back on Lion, restoring Axe's mana as fast as Lion drains it (Axe stays at ~701/865 MP).
/// - `DotaOSS`: `cast_reflected_hero_ability` invokes `on_cast` without starting a channel state on
///   the reflector, so `mana_drain_holds` never ticks for Axe (Axe drops to ~557/865 MP).
/// - Root cause: `crates/dotaoss_server/src/game/systems/item_runtime/spell_shields.rs:377-431`.
/// - Bug class: Reflected channeled ability channel lifecycle omitted.
#[test]
fn dotaoss_bug_lion_mana_drain_lotus_reflection_never_ticks() {
    let (mut s, [lion, axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_lion"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("lion_mana_drain"), 4)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(350)
            .level(18)
            .item("item_lotus_orb")
            .held(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(axe).use_item_on(item("item_lotus_orb"), axe);
    s.advance(0.1.s());
    s.hero(axe).hold();
    s.advance(0.1.s());
    s.hero(lion).cast_on(ab("lion_mana_drain"), axe);
    s.advance(1.5.s());

    s.observe(axe).mana.assert_ge(660);
}

/// Spell Steal leaves Linken's Sphere ready when the target has cast no stealable spell.
/// `crates/dotaoss_server/src/game/systems/cast.rs:268` checks the shield before
/// `rubick_steal.rs:254` checks the donor's spell history.
#[test]
fn dotaoss_bug_spell_steal_checks_donor_history_before_spell_block() {
    let (mut s, [rubick, sven]) = TestServer::arena([
        Seat::rad(HeroId::RUBICK)
            .level(6)
            .learn(Ab::SPELL_STEAL, 1)
            .passive(),
        Seat::dire(HeroId::SVEN)
            .east(145)
            .item("item_sphere")
            .passive(),
    ])
    .build();
    s.observe(sven).item("item_sphere").has.assert_true();
    s.hero(rubick)
        .try_cast_on(Ab::SPELL_STEAL, sven)
        .allow_rejected();
    s.advance(500.ms());
    s.observe(sven)
        .item("item_sphere")
        .cooldown
        .assert_eq(0.ms());
}

/// Catalog case DotaOSS already matches: it passes in DotaOSS and in live Dota 7.42a (build 6997).
///
/// Lotus-reflected Skywrath Mage Arcane Bolt must scale with the reflector's Intelligence, not Skywrath's.
///
/// - Dota `7.42a`: When low-INT Axe (~45 INT) reflects high-INT Skywrath Mage's (~95 INT) Arcane
///   Bolt via Lotus Orb, the reflected bolt uses Axe's INT (~97 net dmg after Shield of the Scion
///   -> Skywrath HP ~1224/1320).
/// - `DotaOSS`: `reflect_tracking_projectile` copies `TrackingPayload::SpellHit` verbatim with
///   Skywrath's precomputed `damage` from Skywrath's 95 INT (~145 net dmg -> HP ~1175/1320).
/// - Root cause: `crates/dotaoss_server/src/game/systems/tracking.rs:681-720`.
/// - Bug class: Reflected tracking projectile stat recomputation.
#[test]
fn tracking_lotus_reflection_reuses_original_caster_damage() {
    let (mut s, [sky, axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_skywrath_mage"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("skywrath_mage_arcane_bolt"), 4)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(350)
            .level(18)
            .item("item_lotus_orb")
            .held(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(axe).use_item_on(item("item_lotus_orb"), axe);
    s.advance(0.1.s());
    s.hero(axe).hold();
    s.advance(0.1.s());
    s.hero(sky).cast_on(ab("skywrath_mage_arcane_bolt"), axe);
    s.advance(1.5.s());

    s.observe(sky).hp.assert_ge(1205);
}

#[test]
fn antimage_counterspell_shard_spawns_illusion_on_hostile_item_reflection() {
    let (mut s, [am, lina]) = arena_all([
        Seat::rad(HeroId::ANTIMAGE)
            .at(ARENA)
            .level(18)
            .max_abilities()
            .shard()
            .refresh(),
        Seat::dire(HeroId::LINA)
            .at(ARENA_EAST)
            .item("item_abyssal_blade")
            .facing(ARENA),
    ]);
    s.hero(am)
        .cast(AbilityId::COUNTERSPELL)
        .until_effect(am, EffectId::COUNTERSPELL);
    s.hero(lina).use_item_on("item_abyssal_blade", am);
    s.wait_for_status(lina, StatusFlags::STUNNED, 1.5.s());
    assert!(s.view(lina).is_stunned() && !s.view(am).is_stunned());
    assert_eq!(s.view(am).allied_illusions_of(HeroId::ANTIMAGE).count(), 1);
}

#[test]
fn arc_warden_spark_wraith_hits_through_linkens_without_consuming_it() {
    let (mut s, [arc, lina]) = arena_all([
        Seat::rad(HeroId::ARC_WARDEN)
            .at(ARENA)
            .learn(AbilityId::SPARK_WRAITH, 1),
        Seat::dire(HeroId::LINA).at(ARENA_EAST).item("item_sphere"),
    ]);
    let mark = s.checkpoint();
    let target = s.view(lina).pos;
    s.hero(arc)
        .cast_on(AbilityId::SPARK_WRAITH, target)
        .until_cast_within(1.s());
    s.wait_until(6.s(), "Spark Wraith damages Lina", |s| {
        s.events_for(lina)
            .since(mark)
            .damaged(lina)
            .by_ability(AbilityId::SPARK_WRAITH)
            .any()
    });
    assert!(s.view(lina).item_ready("item_sphere"));
}

#[test]
fn lifestealer_scepter_infest_is_blocked_by_lotus_without_a_return_cast() {
    let (mut s, [rad, dire]) = arena_all([
        Seat::rad(HeroId::LIFE_STEALER)
            .at(ARENA)
            .level(18)
            .max_abilities()
            .item("item_ultimate_scepter")
            .refresh(),
        Seat::dire(HeroId::LIFE_STEALER)
            .at(east(200))
            .level(18)
            .max_abilities()
            .items(["item_ultimate_scepter", "item_lotus_orb"])
            .refresh(),
    ]);
    s.hero(dire)
        .use_item_on("item_lotus_orb", dire)
        .until_cast_within(1.s());
    s.hero(rad)
        .cast_on(AbilityId::INFEST, dire)
        .until_cast_within(1.5.s());
    s.advance(500.ms());
    s.expect_no_effect(rad, EffectId::INFEST);
    s.expect_no_effect(dire, EffectId::INFEST);
}

#[test]
fn morphling_morph_consumes_linkens_spell_block_instead_of_copying_its_holder() {
    let (mut s, [morph, sven]) = arena_all([
        Seat::rad(HeroId::MORPHLING)
            .at(ARENA)
            .level(18)
            .max_abilities()
            .refresh(),
        Seat::dire(HeroId::SVEN)
            .at(east(400))
            .level(18)
            .item("item_sphere"),
    ]);
    s.hero(morph)
        .cast_on(AbilityId::MORPH, sven)
        .until_cast_within(1.5.s());
    s.advance(300.ms());
    assert!(!s.view(sven).item_ready("item_sphere"));
    s.expect_no_effect(morph, EffectId::MORPH);
}

#[test]
fn sand_king_burrowstrike_ignores_linkens_sphere() {
    let (mut s, [sk, axe]) = arena_all([
        Seat::rad(HeroId::SAND_KING)
            .at(ARENA)
            .learn(AbilityId::BURROWSTRIKE, 1),
        Seat::dire(HeroId::AXE).at(east(350)).item("item_sphere"),
    ]);
    let (hp0, axe_pos) = (s.view(axe).hp, s.view(axe).pos);
    let res = s.hero(sk).try_cast_on(AbilityId::BURROWSTRIKE, axe);
    if res.rejected() == [RejectReason::WrongTargetKind] {
        s.hero(sk)
            .cast_on(AbilityId::BURROWSTRIKE, axe_pos)
            .until_cast_within(1.5.s());
    } else {
        res.expect_accepted();
    }
    s.wait_for_effect(axe, EffectId::BURROWSTRIKE_STUN, 1.5.s());
    // Dota 7.42a build 6997: damage lands 16 ticks (ceil(0.52 s burrow_anim_time × 30)) after the stun.
    s.wait_for_damage_on(sk, axe, 1.s());
    assert!(s.view(axe).hp < hp0 && s.view(axe).item_ready("item_sphere"));
}

#[test]
fn sand_king_burrowstrike_ignores_lotus_orb() {
    let (mut s, [sk, axe]) = arena_all([
        Seat::rad(HeroId::SAND_KING)
            .at(ARENA)
            .learn(AbilityId::BURROWSTRIKE, 1),
        Seat::dire(HeroId::AXE).at(east(350)).item("item_lotus_orb"),
    ]);
    s.hero(axe)
        .use_item_on("item_lotus_orb", axe)
        .until_cast_within(1.s());
    let (hp0, axe_pos) = (s.view(sk).hp, s.view(axe).pos);
    let res = s.hero(sk).try_cast_on(AbilityId::BURROWSTRIKE, axe);
    if res.rejected() == [RejectReason::WrongTargetKind] {
        s.hero(sk)
            .cast_on(AbilityId::BURROWSTRIKE, axe_pos)
            .until_cast_within(1.5.s());
    } else {
        res.expect_accepted();
    }
    s.wait_for_effect(axe, EffectId::BURROWSTRIKE_STUN, 1.5.s());
    // Check reflection through impact, 16 ticks after the stun in Dota 7.42a build 6997.
    s.wait_for_damage_on(sk, axe, 1.s());
    s.expect_no_effect(sk, EffectId::BURROWSTRIKE_STUN);
    assert_eq!(s.view(sk).hp, hp0);
}

#[test]
fn silencer_aoe_last_word_talent_casts_on_ground_and_ignores_linkens() {
    let (mut s, [silencer, axe]) = arena_all([
        Seat::rad(HeroId::SILENCER)
            .at(ARENA)
            .level(20)
            .learn(AbilityId::LAST_WORD, 1)
            .talent(TalentSlot::of::<4>()),
        Seat::dire(HeroId::AXE).at(east(400)).item("item_sphere"),
    ]);
    s.hero(silencer)
        .cast_on(AbilityId::LAST_WORD, east(420))
        .until_effect(axe, EffectId::LAST_WORD);
    assert!(s.view(axe).item_ready("item_sphere"));
}

#[test]
fn skills_counterspell_reflects_fireblast_without_stunning_antimage() {
    let (mut s, [am, ogre]) = TestServer::arena([
        Seat::rad(HeroId::ANTIMAGE)
            .learn(Ab::COUNTERSPELL, 1)
            .passive(),
        Seat::dire(HeroId::OGRE_MAGI)
            .learn(Ab::FIREBLAST, 1)
            .east(300)
            .passive(),
    ])
    .build();
    s.hero(am).cast(Ab::COUNTERSPELL).until_cast();
    s.hero(ogre).cast_on(Ab::FIREBLAST, am).until_cast();
    s.advance(166.ms());
    s.observe(am).stunned.assert_false();
    s.observe(ogre).stunned.assert_true();
}

#[test]
fn skills_extra_morph_ignores_lotus_reflection() {
    let (mut s, [morph, sven]) = TestServer::arena([
        Seat::rad(HeroId::MORPHLING)
            .level(7)
            .learn(Ab::MORPH, 1)
            .learn(Ab::WAVEFORM, 4)
            .passive(),
        Seat::dire(HeroId::SVEN)
            .learn(Ab::WARCRY, 1)
            .item("item_lotus_orb")
            .east(300)
            .passive(),
    ])
    .build();
    s.hero(sven)
        .use_item_on("item_lotus_orb", sven)
        .until_cast();
    s.hero(morph).cast_on(Ab::MORPH, sven).until_cast();
    s.advance(500.ms());
    s.observe(morph).ability(Ab::WARCRY).level.assert_eq(1);
    s.observe(sven).assert_lacks_ability(Ab::WAVEFORM);
}

#[test]
fn skills_extra_counterspell_blocks_spell_steal_without_reflecting_it() {
    let (mut s, [rubick, am]) = TestServer::arena([
        Seat::rad(HeroId::RUBICK)
            .level(6)
            .learn(Ab::SPELL_STEAL, 1)
            .learn(Ab::FADE_BOLT, 1)
            .passive(),
        Seat::dire(HeroId::ANTIMAGE)
            .learn(Ab::COUNTERSPELL, 1)
            .east(300)
            .passive(),
    ])
    .build();
    s.hero(rubick).cast_on(Ab::FADE_BOLT, am).until_cast();
    s.hero(am).cast(Ab::COUNTERSPELL).until_cast();
    s.hero(rubick).cast_on(Ab::SPELL_STEAL, am).until_cast();
    s.advance(500.ms());
    s.observe(rubick).assert_lacks_ability(Ab::COUNTERSPELL);
    s.observe(am).assert_lacks_ability(Ab::FADE_BOLT);
    s.observe(rubick)
        .ability(Ab::SPELL_STEAL)
        .cooldown
        .assert_gt(0.ms());
}

/// Casts `ability` at an Axe under an Echo Shell beside the caster.
fn cast_into_a_lotus(hero: HeroId, ability: Ab) -> (TestServer, [SeatHandle; 2]) {
    let (mut s, [caster, axe]) = TestServer::arena([
        Seat::rad(hero)
            .level(18)
            .learn(ability, 3)
            .items([ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::AXE)
            .level(18)
            .east(120)
            .items([ItemId::LOTUS_ORB, ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.hero(axe).use_item_on(ItemId::LOTUS_ORB, axe).until_cast();
    s.hero(caster).cast_on(ability, axe).until_cast();
    (s, [caster, axe])
}

/// Each grabs the other, neither can channel in the other's grip, and both are let go unharmed.
#[test]
#[ignore = "pv3 RED: a Pulverize sent back lets both go before a slam (live both free and unhurt after 4 ticks; dotaoss 174 to one)"]
fn pulverize_sent_back_lets_both_go_before_a_slam() {
    let (mut s, [beast, axe]) = cast_into_a_lotus(HeroId::PRIMAL_BEAST, Ab::PULVERIZE);
    s.advance(1.s());
    // Control: his own channel is over as well.
    s.observe(beast)
        .has_effect(EffectId::PULVERIZE_SELF)
        .assert_false();
    s.observe_damage(axe).assert_eq(0);
    s.observe_damage(beast).assert_eq(0);
}

#[test]
#[ignore = "pv3 RED: a Life Drain sent back ends as its wearer attacks (live 0 more; dotaoss 440 in 2 s)"]
fn life_drain_sent_back_ends_when_its_wearer_attacks() {
    let (mut s, [pugna, axe]) = cast_into_a_lotus(HeroId::PUGNA, Ab::LIFE_DRAIN);
    s.advance(600.ms());
    // Control: the copy drains until then.
    s.observe_damage(pugna)
        .by_ability(Ab::LIFE_DRAIN)
        .assert_gt(50);
    let _ = s.hero(axe).attack(pugna);
    s.advance(100.ms());
    let m = s.checkpoint();
    s.advance(2.s());
    s.observe_damage_since(m, pugna).by_attack().assert_gt(0);
    s.observe_damage_since(m, pugna)
        .by_ability(Ab::LIFE_DRAIN)
        .assert_eq(0);
}

/// So it is for the copies of Shackles, Fiend's Grip and Mana Drain, here too.
#[test]
#[ignore = "pv3 RED: a Life Drain sent back disarms its wearer while it runs (live disarmed; dotaoss not)"]
fn life_drain_sent_back_disarms_its_wearer_while_it_runs() {
    let (mut s, [pugna, axe]) = cast_into_a_lotus(HeroId::PUGNA, Ab::LIFE_DRAIN);
    s.advance(600.ms());
    s.observe_damage(pugna)
        .by_ability(Ab::LIFE_DRAIN)
        .assert_gt(50);
    s.observe(axe).disarmed.assert_true();
}
