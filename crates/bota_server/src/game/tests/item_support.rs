//! Unit tests for support item mechanics directly on `World` (zero fountain-walk / wire overhead).

use bota_core::{MELEE_CREEP, item_by_key, item_def, map_of, rules, tower_def};
use bota_proto::{
    Cheat, DamageKind, EffectId, EventKind, Fixed, HeroId, Inflictor, ItemId, ItemSlot, MapId,
    ModifierSpec, Order, RejectReason, SlotId, Target, Team, Vec2,
};

use super::hero_harness::spawn_seated;
use crate::game::{Command, Entity, Event, Modifier, Place, Stats, World, wire_id};

fn id(key: &str) -> ItemId {
    item_by_key(key).unwrap()
}
fn src(key: &str, val: &str) -> bota_core::Dec {
    item_def(id(key)).unwrap().value(val).unwrap()[0]
}
fn src_i(key: &str, val: &str) -> i32 {
    src(key, val).int()
}
fn src_ticks(key: &str, val: &str) -> u32 {
    src(key, val).secs().ticks()
}
fn regen_tick(key: &str, val: &str) -> Fixed {
    Fixed::from_ratio(
        src(key, val).hundredths(),
        100 * rules::TICKS_PER_SECOND as i32,
    )
}
fn pt(x: i32, y: i32) -> Vec2 {
    Vec2::from_ints(x, y)
}
fn use_ord(slot: u8) -> Order {
    Order::Use {
        slot: ItemSlot(slot),
        target: Target::None,
    }
}
fn assert_near(got: i64, exp: i64, tol: i64) {
    assert!((got - exp).abs() <= tol, "got={got}, exp={exp} (tol={tol})");
}

/// Three-hero arena on bare `World`: Radiant 0 `(9000,9000)`, Radiant 1 `(8800,9000)`,
/// Dire 2 `(9600,9000)`, all stopped with cheats & full vision enabled.
struct Arena {
    world: World,
    heroes: [Entity; 3],
    events: Vec<Event>,
}

impl Arena {
    fn new() -> Self {
        Self::with_immortality(true)
    }
    fn with_immortality(immortal_heroes: bool) -> Self {
        let mut world = World::new();
        world.all_vision = true;
        world.cheats = true;
        world.immortal_heroes = immortal_heroes;
        let specs = [
            (0, Team::Radiant, pt(9000, 9000)),
            (1, Team::Radiant, pt(8800, 9000)),
            (2, Team::Dire, pt(9600, 9000)),
        ];
        let heroes = specs.map(|(s, t, p)| spawn_seated(&mut world, s, t, HeroId::SHADOW_FIEND, p));
        world.refresh_stats();
        world.refresh_sight();
        let mut a = Self {
            world,
            heroes,
            events: Vec::new(),
        };
        for s in 0..3 {
            a.stop(s);
        }
        a
    }
    fn try_order(&mut self, seat: usize, unit: Option<Entity>, order: Order) -> Vec<RejectReason> {
        let (slot, uid) = (SlotId(seat as u8), unit.map(wire_id));
        if let Err(r) = self.world.validate_order(slot, uid, &order) {
            return vec![r];
        }
        let cmd = Command {
            slot,
            unit: uid,
            order,
            queue: false,
            seq: self.world.tick,
        };
        self.events = self.world.advance_trusted(&[cmd]);
        self.world
            .refused
            .iter()
            .filter(|r| r.slot == slot)
            .map(|r| r.reason)
            .collect()
    }
    fn order(&mut self, seat: usize, order: Order) {
        let r = self.try_order(seat, None, order);
        assert!(r.is_empty(), "order {order:?} refused: {r:?}");
    }
    fn order_for(&mut self, seat: usize, unit: Entity, order: Order) {
        let r = self.try_order(seat, Some(unit), order);
        assert!(r.is_empty(), "order {order:?} refused: {r:?}");
    }
    fn cheat(&mut self, seat: usize, cheat: Cheat) {
        self.order(seat, Order::Cheat { cheat });
    }
    fn step(&mut self, n: u32) {
        for _ in 0..n {
            self.events = self.world.advance_trusted(&[]);
        }
    }
    fn give(&mut self, seat: usize, key: &str) {
        self.cheat(seat, Cheat::Item { item: id(key) });
        self.step(1);
    }
    fn use_slot(&mut self, seat: usize, slot: u8) {
        self.order(seat, use_ord(slot));
    }
    fn use_first(&mut self, seat: usize) {
        self.use_slot(seat, 0);
    }
    fn swap(&mut self, seat: usize, from: u8, to: u8) {
        self.order(
            seat,
            Order::Swap {
                from: ItemSlot(from),
                to: ItemSlot(to),
            },
        );
    }
    fn stop(&mut self, seat: usize) {
        self.order(
            seat,
            Order::Move {
                target: Target::None,
            },
        );
    }
    fn attack(&mut self, seat: usize, target: Entity) {
        self.order(
            seat,
            Order::Attack {
                target: Target::Unit(wire_id(target)),
            },
        );
    }
    fn set_pools(&mut self, seat: usize, health: u8, mana: u8) {
        self.cheat(seat, Cheat::SetPools { health, mana });
    }
    fn damage(&mut self, seat: usize, target: Target, amount: u16, kind: DamageKind) {
        self.cheat(
            seat,
            Cheat::Damage {
                target,
                amount,
                kind,
            },
        );
    }
    fn apply_mod(&mut self, seat: usize, spec: ModifierSpec, ticks: u32) {
        self.cheat(
            seat,
            Cheat::ApplyModifier {
                target: Target::None,
                spec,
                ticks,
            },
        );
    }
    fn spell_immune(&mut self, seat: usize, target: Target, ticks: u32) {
        self.cheat(seat, Cheat::SpellImmunity { target, ticks });
    }
    fn teleport(&mut self, seat: usize, at: Vec2) {
        self.cheat(seat, Cheat::Teleport { at });
        self.stop(seat);
    }
    fn spawn_tower(&mut self, team: Team, at: Vec2) -> Entity {
        self.world.spawn_building(
            tower_def(1),
            team,
            at,
            Place::Tower {
                lane: rules::LANE_MID,
                tier: 1,
            },
        )
    }
    fn stats(&self, seat: usize) -> Stats {
        *self.world.stats.get(self.heroes[seat]).unwrap()
    }
    fn hp(&self, seat: usize) -> i32 {
        self.world
            .health
            .get(self.heroes[seat])
            .unwrap()
            .hp
            .to_int()
    }
    fn max_hp(&self, seat: usize) -> i32 {
        self.stats(seat).max_hp.to_int()
    }
    /// What each mend of `seat`'s hero in the last tick was good for: health, then mana.
    fn mended(&self, seat: usize) -> Vec<(i32, i32)> {
        let hero = wire_id(self.heroes[seat]);
        self.events
            .iter()
            .filter_map(|event| match event.kind() {
                EventKind::Healed {
                    target,
                    amount,
                    mana,
                    ..
                } if target == hero => Some((amount, mana)),
                _ => None,
            })
            .collect()
    }
    fn mana(&self, seat: usize) -> i32 {
        self.world
            .mana
            .get(self.heroes[seat])
            .unwrap()
            .mana
            .to_int()
    }
    fn pos(&self, seat: usize) -> Vec2 {
        self.world.transform.get(self.heroes[seat]).unwrap().pos
    }
    fn item_active(&self, seat: usize, slot: usize) -> Option<bool> {
        let s = self
            .world
            .inventory
            .get(self.heroes[seat])?
            .slots
            .get(slot)?
            .as_ref()?;
        Some(s.active && s.passive_wait == 0)
    }
    fn item_cd(&self, seat: usize, slot: usize) -> u32 {
        self.world.inventory.get(self.heroes[seat]).unwrap().slots[slot]
            .unwrap()
            .cooldown
    }
    fn effect_on(&self, entity: Entity, effect: EffectId) -> Option<Modifier> {
        self.world
            .modifiers
            .get(entity)?
            .active()
            .find(|m| m.kind.effect_id() == effect)
            .copied()
    }
    fn effect(&self, seat: usize, effect: EffectId) -> Option<Modifier> {
        self.effect_on(self.heroes[seat], effect)
    }
    fn stacks_on(&self, entity: Entity, effect: EffectId) -> Option<u32> {
        self.effect_on(entity, effect).and_then(|m| m.kind.stacks())
    }
    fn stacks(&self, seat: usize, effect: EffectId) -> Option<u32> {
        self.stacks_on(self.heroes[seat], effect)
    }
    fn has_effect(&self, seat: usize, effect: EffectId) -> bool {
        self.effect(seat, effect).is_some()
    }
    fn healed(&self, target: Entity, key: &str) -> Option<(i32, i32)> {
        let (tid, used) = (wire_id(target), id(key));
        self.events.iter().find_map(|e| match e.kind() {
            EventKind::Healed {
                target: t,
                amount,
                mana,
                inflictor: Some(Inflictor::Item(i)),
                ..
            } if t == tid && i == used => Some((amount, mana)),
            _ => None,
        })
    }
    fn next_item_dmg(&mut self, target: Entity, key: &str) -> (Option<bota_proto::EntityId>, i32) {
        let (tid, used) = (wire_id(target), id(key));
        for _ in 0..2 * rules::TICKS_PER_SECOND + 1 {
            if let Some(hit) = self.events.iter().find_map(|e| match e.kind() {
                EventKind::Damaged {
                    source,
                    target: v,
                    amount,
                    inflictor: Some(Inflictor::Item(i)),
                    ..
                } if v == tid && i == used => Some((source, amount)),
                _ => None,
            }) {
                return hit;
            }
            self.step(1);
        }
        panic!("no item damage from {key}");
    }
    fn illusions(&self, seat: usize) -> Vec<Entity> {
        let o = self.heroes[seat];
        self.world
            .entities
            .iter()
            .filter(|&e| self.world.illusion.get(e).is_some_and(|il| il.of == o))
            .collect()
    }
    fn wait_for(&mut self, max: u32, pred: impl Fn(&Self) -> bool) -> bool {
        for _ in 0..max {
            if pred(self) {
                return true;
            }
            self.step(1);
        }
        pred(self)
    }
}

// 1. Passive Auras (Headdress, Basilius, Buckler, Assault, AoE expansion)
#[test]
fn headdress_basilius_and_buckler_auras_linger_dedup_and_stop_in_backpack() {
    let mut a = Arena::new();
    let (before, enemy) = (a.stats(1).hp_regen, a.stats(2).hp_regen);
    a.give(0, "item_headdress");
    assert!(a.stats(1).hp_regen > before && a.stats(2).hp_regen == enemy);
    a.teleport(1, pt(12000, 9000));
    assert!(a.stats(1).hp_regen > before);
    a.step(rules::AURA_LINGER_TICKS + 1);
    assert_eq!(a.stats(1).hp_regen, before);

    let mut b = Arena::new();
    let (before, enemy) = (b.stats(1).mana_regen, b.stats(2).mana_regen);
    b.give(0, "item_ring_of_basilius");
    let shared = b.stats(1).mana_regen;
    assert_near(
        (shared.raw - before.raw).into(),
        regen_tick("item_ring_of_basilius", "aura_mana_regen")
            .raw
            .into(),
        2,
    );
    b.give(0, "item_ring_of_basilius");
    assert_eq!(
        (b.stats(1).mana_regen, b.stats(2).mana_regen),
        (shared, enemy)
    );

    let mut c = Arena::new();
    let (before, enemy) = (c.stats(1).armor, c.stats(2).armor);
    c.give(0, "item_buckler");
    assert_eq!(
        c.stats(1).armor - before,
        Fixed::from_int(src_i("item_buckler", "bonus_aoe_armor"))
    );
    assert_eq!(c.stats(2).armor, enemy);
    c.swap(0, 0, 6);
    c.step(rules::AURA_LINGER_TICKS + 1);
    assert_eq!(c.stats(1).armor, before);
}

#[test]
fn assault_emits_allied_and_enemy_auras_on_heroes_and_towers() {
    let mut a = Arena::new();
    let ally_t = a.spawn_tower(Team::Radiant, pt(9000, 9300));
    let enemy_t = a.spawn_tower(Team::Dire, pt(9000, 8700));
    a.world.settle();
    a.step(1);
    let (ally_ar, ally_as, enemy_ar) =
        (a.stats(1).armor, a.stats(1).attack_speed, a.stats(2).armor);
    let (at0, et0) = (
        *a.world.stats.get(ally_t).unwrap(),
        *a.world.stats.get(enemy_t).unwrap(),
    );

    a.give(0, "item_assault");
    let pos_ar = Fixed::from_int(src_i("item_assault", "aura_positive_armor"));
    let neg_ar = Fixed::from_int(src_i("item_assault", "aura_negative_armor"));
    let pos_as = Fixed::from_int(src_i("item_assault", "aura_attack_speed"));
    assert_eq!(
        (
            a.stats(1).armor - ally_ar,
            a.stats(1).attack_speed - ally_as,
            a.stats(2).armor - enemy_ar
        ),
        (pos_ar, pos_as, neg_ar)
    );
    let (at1, et1) = (
        *a.world.stats.get(ally_t).unwrap(),
        *a.world.stats.get(enemy_t).unwrap(),
    );
    assert_eq!(
        (at1.armor - at0.armor, at1.attack_speed - at0.attack_speed),
        (pos_ar, pos_as)
    );
    assert_eq!(
        (et1.armor - et0.armor, et1.attack_speed),
        (neg_ar, et0.attack_speed)
    );
}

#[test]
fn passive_aura_expands_and_contracts_with_aoe_bonus_item() {
    let mut a = Arena::new();
    let base = a.stats(1).hp_regen;
    a.give(0, "item_headdress");
    a.teleport(
        1,
        a.pos(0)
            + pt(
                src_i("item_headdress", "aura_radius")
                    + src_i("item_shivas_guard", "bonus_aoe") / 2,
                0,
            ),
    );
    a.step(rules::AURA_LINGER_TICKS + 1);
    assert_eq!(a.stats(1).hp_regen, base);
    a.give(0, "item_shivas_guard");
    assert!(a.stats(1).hp_regen > base);
    a.swap(0, 1, 6);
    a.step(rules::AURA_LINGER_TICKS + 1);
    assert_eq!(a.stats(1).hp_regen, base);
}

// 2. Heals, Mana, Lockouts, Greaves Dispel
#[test]
fn mekansm_arcane_boots_and_greaves_restoration_rules() {
    let mut a = Arena::new();
    a.give(0, "item_mekansm");
    a.give(1, "item_mekansm");
    a.set_pools(1, 25, 100);
    a.set_pools(2, 25, 100);
    a.use_first(0);
    let exp = src_i("item_mekansm", "heal_amount");
    assert_eq!(a.mended(1), [(exp, 0)], "an ally mended by heal_amount");
    assert_eq!(a.mended(2), [], "an enemy not at all");
    a.set_pools(1, 25, 100);
    a.use_first(1);
    assert_eq!(a.mended(1), [], "the lockout keeps a second Mekansm off");

    let mut b = Arena::new();
    b.give(0, "item_arcane_boots");
    for s in 0..3 {
        b.set_pools(s, 100, 0);
    }
    b.use_first(0);
    let exp = src_i("item_arcane_boots", "replenish_amount");
    assert_eq!(
        b.mended(1),
        [(0, exp)],
        "an ally replenished by replenish_amount"
    );
    assert_eq!(b.mended(2), [], "an enemy not at all");
    let ms = b.stats(0).move_speed;
    b.give(0, "item_boots");
    assert_eq!(b.stats(0).move_speed, ms);

    let mut c = Arena::new();
    c.give(0, "item_guardian_greaves");
    c.set_pools(0, 10, 0);
    c.set_pools(1, 10, 0);
    c.step(1);
    assert_eq!(c.stats(0).hp_regen, c.stats(1).hp_regen);
    let (hp, mana) = (c.hp(1), c.mana(1));
    c.use_first(0);
    assert!(c.hp(1) - hp >= src_i("item_guardian_greaves", "replenish_health"));
    assert!(c.mana(1) - mana >= src_i("item_guardian_greaves", "replenish_mana") - 1);

    for key in ["item_mekansm", "item_arcane_boots", "item_guardian_greaves"] {
        let mut d = Arena::new();
        d.give(0, key);
        d.use_first(0);
        assert!(d.events.iter().all(|e| !matches!(
            e.kind(),
            EventKind::Healed {
                amount: 0,
                mana: 0,
                ..
            }
        )));
    }
}

#[test]
fn guardian_greaves_carry_their_bonus_mana() {
    let mut a = Arena::new();
    a.give(0, "item_guardian_greaves");
    a.step(1);
    assert_eq!(
        (a.stats(0).max_mana - a.stats(1).max_mana).to_int(),
        src_i("item_guardian_greaves", "bonus_mana")
    );
}

#[test]
fn greaves_restore_mana_during_mekansm_health_lockout_and_self_dispel_shiva() {
    let mut a = Arena::new();
    a.give(0, "item_mekansm");
    a.give(1, "item_guardian_greaves");
    a.use_first(0);
    a.set_pools(0, 25, 0);
    a.use_first(1);
    let (hp, mana) = a.healed(a.heroes[0], "item_guardian_greaves").unwrap();
    assert!(
        hp == 0 && mana > 0 && a.mana(0) > src_i("item_guardian_greaves", "replenish_mana") - 2
    );

    let mut b = Arena::new();
    b.give(0, "item_guardian_greaves");
    b.give(2, "item_shivas_guard");
    b.use_first(2);
    let slow = item_def(id("item_shivas_guard")).unwrap().modifiers[1].effect;
    assert!(b.wait_for(90, |x| x.has_effect(0, slow)));
    let slowed = b.stats(0).move_speed;
    b.use_first(0);
    assert!(!b.has_effect(0, slow) && b.stats(0).move_speed > slowed);
}

#[test]
fn shared_recovery_lockout_uses_prior_casters_cooldown() {
    for (first, second, r1, r2) in [
        ("item_mekansm", "item_guardian_greaves", 10_000, 10_000),
        ("item_guardian_greaves", "item_mekansm", 10_000, 10_000),
        ("item_mekansm", "item_guardian_greaves", 5_000, 10_000),
        ("item_guardian_greaves", "item_mekansm", 10_000, 5_000),
    ] {
        let mut a = Arena::new();
        for (seat, rate) in [(0, r1), (1, r2)] {
            a.apply_mod(
                seat,
                ModifierSpec {
                    cooldown_rate: rate,
                    ..ModifierSpec::NOMINAL
                },
                10_000,
            );
        }
        a.give(0, first);
        a.give(1, second);
        a.set_pools(0, 25, 100);
        a.use_first(0);
        let cast_at = a.world.tick;
        let cd =
            |k, r: u32| item_def(id(k)).unwrap().cooldown * r / 10_000 - rules::TICKS_PER_SECOND;
        let (prior, next) = (cd(first, r1 as u32), cd(second, r2 as u32));
        let probe = (prior + next) / 2;
        a.set_pools(0, 25, 100);
        a.step(probe - (a.world.tick - cast_at) - 1);
        a.use_first(1);
        assert_eq!(a.world.tick - cast_at, probe);
        assert_eq!(
            a.healed(a.heroes[0], second).is_some_and(|(hp, _)| hp > 0),
            probe >= prior
        );
    }
}

#[test]
fn receiver_cooldown_timers_visibility_persistence_and_death_clear() {
    for (key, idx) in [("item_mekansm", 1), ("item_pipe", 2)] {
        let mut a = Arena::new();
        a.give(0, key);
        a.use_first(0);
        let def = item_def(id(key)).unwrap();
        assert_eq!(
            a.effect(1, def.modifiers[idx].effect).unwrap().ticks_left,
            Some(def.cooldown - rules::TICKS_PER_SECOND)
        );
    }

    let mut a = Arena::new();
    a.apply_mod(
        0,
        ModifierSpec {
            cooldown_rate: 5000,
            ..ModifierSpec::NOMINAL
        },
        10_000,
    );
    a.give(0, "item_pipe");
    a.give(1, "item_pipe");
    let def = item_def(id("item_pipe")).unwrap();
    let barrier = def.modifiers[1].effect;
    a.use_first(0);
    a.step(def.cooldown / 2 - rules::TICKS_PER_SECOND - 2);
    assert!(!a.has_effect(0, barrier));
    a.use_first(1);
    assert!(!a.has_effect(0, barrier));
    a.cheat(1, Cheat::Refresh);
    a.use_first(1);
    assert!(a.has_effect(0, barrier));

    for key in ["item_mekansm", "item_pipe"] {
        let mut d = Arena::with_immortality(false);
        d.give(0, key);
        d.give(1, key);
        d.use_first(0);
        d.damage(0, Target::None, 1000, DamageKind::Pure);
        assert!(d.world.seats[0].respawn_left > 0);
        d.cheat(0, Cheat::Respawn);
        d.teleport(0, pt(9000, 9000));
        d.set_pools(0, 25, 100);
        d.use_first(1);
        if key == "item_mekansm" {
            assert!(d.healed(d.heroes[0], key).is_some_and(|(hp, _)| hp > 0));
        } else {
            assert!(d.has_effect(0, item_def(id(key)).unwrap().modifiers[1].effect));
        }
    }
}

// 3. Pipe Barrier Mitigation & Tower Protection
#[test]
fn pipe_barrier_mitigates_magic_ignores_physical_and_protects_towers() {
    let mut a = Arena::new();
    let tower = a.spawn_tower(Team::Radiant, pt(9000, 9300));
    a.give(0, "item_pipe");
    a.use_first(0);
    let bid = item_def(id("item_pipe")).unwrap().modifiers[1].effect;
    let full = a.stacks(1, bid).unwrap();
    assert_eq!(full, src_i("item_pipe", "barrier_block") as u32);

    let hp = a.hp(1);
    a.damage(1, Target::None, 100, DamageKind::Magical);
    let reduced = bota_core::Damage::whole(100)
        .mitigate(
            DamageKind::Magical,
            a.stats(1).armor,
            a.stats(1).magic_resist_bp,
        )
        .ceil();
    assert_eq!(
        (full - a.stacks(1, bid).unwrap(), a.hp(1)),
        (reduced as u32, hp)
    );

    let after = a.stacks(1, bid).unwrap();
    a.damage(1, Target::None, 100, DamageKind::Physical);
    assert!(a.stacks(1, bid).unwrap() == after && a.hp(1) < hp);

    let t_full = a.stacks_on(tower, bid).unwrap();
    let t_hp = a.world.health.get(tower).unwrap().hp;
    a.damage(0, Target::Unit(wire_id(tower)), 100, DamageKind::Magical);
    assert!(
        a.stacks_on(tower, bid).unwrap() < t_full && a.world.health.get(tower).unwrap().hp == t_hp
    );
}

// 4. Drums of Endurance & Boots of Bearing
#[test]
fn drums_and_bearing_endurance_slow_immunity_shared_families_and_cooldown() {
    let mut a = Arena::new();
    a.give(0, "item_ancient_janggo");
    assert_eq!(
        a.world.inventory.get(a.heroes[0]).unwrap().slots[0]
            .unwrap()
            .charges,
        0
    );
    let (ms, as_) = (a.stats(1).move_speed, a.stats(1).attack_speed);
    a.use_first(0);
    assert_eq!(
        a.stats(1).attack_speed - as_,
        Fixed::from_int(src_i("item_ancient_janggo", "bonus_attack_speed_pct"))
    );
    assert!(a.stats(1).move_speed > ms);
    a.step(src_ticks("item_ancient_janggo", "duration") + 1);
    assert_eq!((a.stats(1).attack_speed, a.stats(1).move_speed), (as_, ms));

    let mut b = Arena::new();
    let regen = b.stats(1).hp_regen;
    b.give(0, "item_boots_of_bearing");
    assert_near(
        (b.stats(1).hp_regen.raw - regen.raw).into(),
        regen_tick("item_boots_of_bearing", "aura_health_regen")
            .raw
            .into(),
        2,
    );
    b.give(2, "item_shivas_guard");
    b.use_first(2);
    let slow = item_def(id("item_shivas_guard")).unwrap().modifiers[1].effect;
    assert!(b.wait_for(90, |x| x.has_effect(1, slow)));
    let (slowed, as_) = (b.stats(1).move_speed, b.stats(1).attack_speed);
    b.use_first(0);
    let immune = b.stats(1).move_speed;
    assert!(immune > slowed);
    assert_eq!(
        b.stats(1).attack_speed - as_,
        Fixed::from_int(src_i("item_boots_of_bearing", "bonus_attack_speed_pct"))
    );
    b.step(src_ticks("item_boots_of_bearing", "bonus_ms_duration"));
    assert!(b.stats(1).move_speed < immune && b.stats(1).move_speed > slowed);

    let mut c = Arena::new();
    c.give(0, "item_ancient_janggo");
    let aura_ms = c.stats(0).move_speed;
    c.give(1, "item_boots_of_bearing");
    assert_eq!(c.stats(0).move_speed, aura_ms);
    let as_ = c.stats(0).attack_speed;
    let pct_ms =
        |k| i64::from(aura_ms.raw) * i64::from(100 + src_i(k, "bonus_movement_speed_pct")) / 100;
    c.use_first(0);
    assert_near(
        c.stats(0).move_speed.raw.into(),
        pct_ms("item_ancient_janggo"),
        1,
    );
    c.use_first(1);
    assert_near(
        c.stats(0).move_speed.raw.into(),
        pct_ms("item_boots_of_bearing"),
        1,
    );
    assert_eq!(
        c.stats(0).attack_speed - as_,
        Fixed::from_int(src_i("item_boots_of_bearing", "bonus_attack_speed_pct"))
    );

    let mut d = Arena::new();
    d.give(0, "item_ancient_janggo");
    d.give(0, "item_boots_of_bearing");
    d.use_first(0);
    assert!(
        d.item_cd(0, 1) > 0 && d.try_order(0, None, use_ord(1)) == vec![RejectReason::OnCooldown]
    );
    d.cheat(0, Cheat::Refresh);
    d.use_slot(0, 1);
    assert!(d.item_cd(0, 0) > 0);
}

// 5. Vladmir's Offering
#[test]
fn vladmir_shares_damage_armor_mana_regen_and_attack_lifesteal() {
    let mut a = Arena::new();
    let s0 = a.stats(1);
    a.give(0, "item_vladmir");
    assert!(
        a.stats(1).damage > s0.damage
            && a.stats(1).armor > s0.armor
            && a.stats(1).mana_regen > s0.mana_regen
    );
    a.set_pools(1, 25, 100);
    a.teleport(1, pt(9350, 9000));
    let hp = a.hp(1);
    let regen_sec = (a.stats(1).hp_regen.raw * rules::TICKS_PER_SECOND as i32) / Fixed::ONE.raw + 1;
    let foe = a.heroes[2];
    a.attack(1, foe);
    a.step(30);
    assert!(a.hp(1) > hp + regen_sec + 1);
}

// 6. Radiance (toggle, non-stacking burn, TP channel, illusions)
#[test]
fn radiance_toggle_nonstacking_burn_evasion_and_tp_channel() {
    let mut a = Arena::new();
    a.give(0, "item_radiance");
    let evasion = a.stats(0).evasion;
    assert_eq!(a.item_active(0, 0), Some(true));
    a.step(rules::TICKS_PER_SECOND + 1);
    let single = a.max_hp(2) - a.hp(2);
    assert!(single > 0);
    a.give(1, "item_radiance");
    a.set_pools(2, 100, 100);
    a.step(rules::TICKS_PER_SECOND);
    assert_eq!(a.max_hp(2) - a.hp(2), single);
    a.use_first(0);
    a.use_first(1);
    assert_eq!(
        (a.item_active(0, 0), a.stats(0).evasion),
        (Some(false), evasion)
    );
    a.step(rules::AURA_LINGER_TICKS + 1);
    a.set_pools(2, 100, 100);
    a.step(rules::TICKS_PER_SECOND + 1);
    assert_eq!(a.hp(2), a.max_hp(2));

    let mut b = Arena::new();
    let tower = b.spawn_tower(Team::Radiant, pt(7000, 9000));
    b.give(0, "item_radiance");
    b.cheat(
        0,
        Cheat::Item {
            item: ItemId::TOWN_PORTAL_SCROLL,
        },
    );
    b.cheat(0, Cheat::StartGame);
    b.cheat(0, Cheat::Refresh);
    b.order(
        0,
        Order::Use {
            slot: ItemSlot(rules::TOWN_PORTAL_SLOT as u8),
            target: Target::Unit(wire_id(tower)),
        },
    );
    assert!(b.wait_for(30, |x| x.world.is_channelling(x.heroes[0])));
    b.use_first(0);
    assert!(b.world.is_channelling(b.heroes[0]) && b.item_active(0, 0) == Some(false));
}

#[test]
fn radiance_illusion_uses_illusion_burn_and_yields_to_real_carrier() {
    let mut a = Arena::new();
    a.give(0, "item_radiance");
    a.teleport(0, pt(7000, 9000));
    a.world.make_rune_illusions(a.heroes[0]);
    let il = a.illusions(0)[0];
    a.order_for(
        0,
        il,
        Order::Cheat {
            cheat: Cheat::Teleport { at: pt(9500, 9000) },
        },
    );
    a.order_for(
        0,
        il,
        Order::Move {
            target: Target::None,
        },
    );
    let mr = a.stats(2).magic_resist_bp;
    let mit = |d| bota_core::mitigate(d, DamageKind::Magical, Fixed::ZERO, mr);
    assert_eq!(
        a.next_item_dmg(a.heroes[2], "item_radiance"),
        (
            Some(wire_id(il)),
            mit(src_i("item_radiance", "aura_damage_illusions"))
        )
    );
    a.teleport(0, pt(9500, 9000));
    assert_eq!(
        a.next_item_dmg(a.heroes[2], "item_radiance"),
        (
            Some(wire_id(a.heroes[0])),
            mit(src_i("item_radiance", "aura_damage"))
        )
    );
}

// 7. Shiva's Guard & Spell Immunity
#[test]
fn shivas_wave_tracking_single_hit_status_resist_and_aura_pierce() {
    let mut a = Arena::new();
    a.give(0, "item_shivas_guard");
    let hp = a.hp(2);
    a.use_first(0);
    a.step(10);
    assert_eq!(a.hp(2), hp);
    a.teleport(0, pt(10400, 9000));
    a.step(40);
    assert_eq!(a.hp(2), hp);

    let (ally_id, enemy_id, shiva) = (
        wire_id(a.heroes[1]),
        wire_id(a.heroes[2]),
        id("item_shivas_guard"),
    );
    let mut hits = 0u32;
    for _ in 0..35 {
        for e in &a.events {
            if let EventKind::Damaged {
                target,
                inflictor: Some(Inflictor::Item(u)),
                ..
            } = e.kind()
                && u == shiva
            {
                assert_ne!(target, ally_id);
                if target == enemy_id {
                    hits += 1;
                }
            }
        }
        a.step(1);
    }
    assert!(
        hits == 1 && a.hp(2) < hp && a.has_effect(2, item_def(shiva).unwrap().modifiers[1].effect)
    );

    let mut b = Arena::new();
    b.apply_mod(
        2,
        ModifierSpec {
            status_resist: 5000,
            ..ModifierSpec::NOMINAL
        },
        1000,
    );
    b.give(0, "item_shivas_guard");
    let speed = b.stats(2).move_speed;
    b.use_first(0);
    let slow = item_def(shiva).unwrap().modifiers[1].effect;
    assert!(b.wait_for(90, |x| x.has_effect(2, slow)));
    // Half of `blast_debuff_duration` under 50% status resistance, whole on the tick it lands.
    assert_eq!(
        b.effect(2, slow).unwrap().ticks_left.unwrap(),
        src_ticks("item_shivas_guard", "blast_debuff_duration") / 2,
    );
    let exp_ms = i64::from(speed.raw)
        * i64::from(100 + src_i("item_shivas_guard", "blast_movement_speed"))
        / 100;
    assert_near(b.stats(2).move_speed.raw.into(), exp_ms, 1);

    let mut c = Arena::new();
    let as_ = c.stats(2).attack_speed;
    c.spell_immune(2, Target::None, 10 * rules::TICKS_PER_SECOND);
    assert!(c.stats(2).spell_immune);
    c.give(0, "item_shivas_guard");
    assert_eq!(
        c.stats(2).attack_speed,
        as_ + Fixed::from_int(src_i("item_shivas_guard", "aura_attack_speed"))
    );
}

#[test]
fn magical_item_effects_respect_spell_immunity_and_spare_allies() {
    for key in ["item_radiance", "item_shivas_guard"] {
        let mut a = Arena::new();
        a.give(0, key);
        a.set_pools(1, 50, 100);
        a.set_pools(2, 50, 100);
        let (enemy, ally) = (wire_id(a.heroes[2]), wire_id(a.heroes[1]));
        a.spell_immune(0, Target::Unit(enemy), 1000);
        let before = a.hp(2);
        let def = item_def(id(key)).unwrap();
        let horizon = match def.effect {
            bota_core::UseSpec::Wave(w) => {
                a.use_first(0);
                (w.radius as u32 * rules::TICKS_PER_SECOND).div_ceil(w.speed as u32) + 2
            }
            _ => def.modifiers.iter().find_map(|m| m.pulse).unwrap().period * 2,
        };
        for _ in 0..horizon {
            assert!(!a.events.iter().any(|e| matches!(
                e.kind(),
                EventKind::Damaged { target, kind: DamageKind::Magical, inflictor: Some(Inflictor::Item(u)), .. }
                if target == ally && u == id(key)
            )));
            a.step(1);
        }
        // 7.33+ Debuff Immunity: Magical item damage lands through BKB reduced by +60% MR.
        assert!(a.hp(2) < before, "{key}: magical damage passes through BKB");
    }
}

// 8. Tranquil Boots (break, refresh, CDR, creeps, stash disassembly, illusions)
#[test]
fn tranquil_boots_break_cdr_ignore_spells_creeps_and_stay_broken_on_illusions() {
    let mut a = Arena::new();
    let base_regen = a.stats(0).hp_regen;
    a.give(0, "item_tranquil_boots");
    let (normal_ms, healthy_regen) = (a.stats(0).move_speed, a.stats(0).hp_regen);
    assert_near(
        (healthy_regen.raw - base_regen.raw).into(),
        regen_tick("item_tranquil_boots", "bonus_health_regen")
            .raw
            .into(),
        2,
    );
    let (hp, h0) = (a.hp(0), a.heroes[0]);
    a.attack(2, h0);
    assert!(a.wait_for(90, |x| x.hp(0) < hp));
    a.stop(2);
    let broken_regen = regen_tick("item_tranquil_boots", "broken_health_regen");
    let lost_ms = src_i("item_tranquil_boots", "bonus_movement_speed")
        - src_i("item_tranquil_boots", "broken_movement_speed");
    assert_eq!(
        (a.stats(0).hp_regen, normal_ms - a.stats(0).move_speed),
        (base_regen + broken_regen, Fixed::from_int(lost_ms))
    );
    a.cheat(0, Cheat::Refresh);
    assert_eq!(a.stats(0).hp_regen, base_regen + broken_regen);
    a.step(src_ticks("item_tranquil_boots", "break_time"));
    assert_eq!(
        (a.stats(0).hp_regen, a.stats(0).move_speed),
        (healthy_regen, normal_ms)
    );

    let hp = a.hp(0);
    a.damage(0, Target::None, 20, DamageKind::Magical);
    assert!(a.hp(0) < hp && a.item_active(0, 0) == Some(true));
    let creep = a.world.spawn_creep(
        &MELEE_CREEP,
        Team::Radiant,
        pt(8700, 9000),
        rules::LANE_MID,
        0,
    );
    a.world.refresh_stats();
    let chp = a.world.health.get(creep).unwrap().hp.to_int();
    a.damage(
        0,
        Target::Unit(wire_id(creep)),
        (chp * 3 / 4) as u16,
        DamageKind::Pure,
    );
    let (att, cid) = (wire_id(a.heroes[0]), wire_id(creep));
    a.attack(0, creep);
    assert!(a.wait_for(90, |x| x.events.iter().any(|e| matches!(e.kind(), EventKind::Damaged { source: Some(s), target: t, inflictor: None, .. } if s == att && t == cid))));
    assert_eq!(a.item_active(0, 0), Some(true));

    let mut b = Arena::new();
    b.apply_mod(
        0,
        ModifierSpec {
            cooldown_rate: 5000,
            ..ModifierSpec::NOMINAL
        },
        1000,
    );
    b.give(0, "item_tranquil_boots");
    let (intact, hp, h0) = (b.stats(0).hp_regen, b.hp(0), b.heroes[0]);
    b.attack(2, h0);
    assert!(b.wait_for(90, |x| x.hp(0) < hp));
    b.stop(2);
    let left = b.item_cd(0, 0);
    assert_eq!(left, src_ticks("item_tranquil_boots", "break_time") / 2 - 1);
    b.step(left - 1);
    assert!(b.stats(0).hp_regen < intact);
    b.step(1);
    assert_eq!(b.stats(0).hp_regen, intact);

    let mut c = Arena::new();
    let base = c.stats(0);
    c.give(0, "item_tranquil_boots");
    let intact = c.stats(0).hp_regen;
    c.world.make_rune_illusions(c.heroes[0]);
    c.step(1);
    let ils = c.illusions(0);
    assert_eq!(ils.len(), bota_core::ILLUSION_RUNE_COUNT);
    let (br_regen, br_ms) = (
        base.hp_regen + broken_regen,
        base.move_speed + Fixed::from_int(src_i("item_tranquil_boots", "broken_movement_speed")),
    );
    for &il in &ils {
        let st = c.world.stats.get(il).unwrap();
        assert_eq!((st.hp_regen, st.move_speed), (br_regen, br_ms));
    }
    assert_eq!(c.stats(0).hp_regen, intact);
    c.step(src_ticks("item_tranquil_boots", "break_time") + 1);
    for il in ils {
        assert_eq!(c.world.stats.get(il).unwrap().hp_regen, br_regen);
    }
}

#[test]
fn tranquil_boots_disassembled_from_stash_remember_break() {
    fn cmd(world: &mut World, order: Order) {
        world.advance_trusted(&[Command {
            slot: SlotId(0),
            unit: None,
            order,
            queue: false,
            seq: world.tick,
        }]);
        assert!(world.refused.is_empty());
    }
    let mut cfg = super::support::config_with_rules(MapId(0), bota_proto::RulePreset::SoloMid);
    cfg.cheats = true;
    let mut world = World::for_match(&cfg, cfg.rng());
    let hero = world.seats[0].unit.unwrap();
    world.transform.get_mut(hero).unwrap().pos =
        bota_core::fountain_pos(map_of(MapId(0)), Team::Radiant);
    world.seats[0].gold = 10_000;
    cmd(
        &mut world,
        Order::Buy {
            item: id("item_tranquil_boots"),
        },
    );
    let normal_regen = world.stats.get(hero).unwrap().hp_regen;
    cmd(
        &mut world,
        Order::Swap {
            from: ItemSlot(0),
            to: ItemSlot(9),
        },
    );
    cmd(&mut world, Order::Disassemble { slot: ItemSlot(9) });
    let parts: Vec<_> = world.seats[0]
        .stash
        .slots
        .iter()
        .enumerate()
        .filter_map(|(i, s)| s.map(|_| ItemSlot(9 + i as u8)))
        .collect();
    assert_eq!(
        parts.len(),
        item_def(id("item_tranquil_boots"))
            .unwrap()
            .components
            .len()
    );
    for slot in parts {
        cmd(
            &mut world,
            Order::SetCombineLock {
                slot,
                locked: false,
            },
        );
    }
    let re = world.seats[0]
        .stash
        .slots
        .iter()
        .position(|s| s.is_some_and(|st| st.id == id("item_tranquil_boots")))
        .unwrap();
    cmd(
        &mut world,
        Order::Swap {
            from: ItemSlot(9 + re as u8),
            to: ItemSlot(0),
        },
    );
    world.transform.get_mut(hero).unwrap().pos = pt(8000, 5000);
    for _ in 0..rules::FOUNTAIN_HEAL_LINGER_TICKS + 1 {
        world.advance_trusted(&[]);
    }
    assert!(world.stats.get(hero).unwrap().hp_regen < normal_regen);
}

// 9. Illusion MKB Pierce Rider
#[test]
fn illusion_attacks_keep_share_while_mkb_pierce_uses_illusion_value() {
    let mut a = Arena::new();
    a.give(0, "item_monkey_king_bar");
    a.world.make_rune_illusions(a.heroes[0]);
    let il = a.illusions(0)[0];
    a.order_for(
        0,
        il,
        Order::Cheat {
            cheat: Cheat::Teleport { at: pt(9500, 9000) },
        },
    );
    a.order_for(
        0,
        il,
        Order::Attack {
            target: Target::Unit(wire_id(a.heroes[2])),
        },
    );
    let (il_st, tgt_st) = (*a.world.stats.get(il).unwrap(), a.stats(2));
    let (il_id, tgt_id, mkb) = (
        wire_id(il),
        wire_id(a.heroes[2]),
        id("item_monkey_king_bar"),
    );
    let (mut magical, mut physical) = (None, Vec::new());
    for _ in 0..300 {
        for e in &a.events {
            if let EventKind::Damaged {
                source: Some(s),
                target: v,
                amount,
                kind,
                inflictor,
                ..
            } = e.kind()
                && s == il_id
                && v == tgt_id
            {
                match kind {
                    DamageKind::Physical => physical.push(amount),
                    DamageKind::Magical if inflictor == Some(Inflictor::Item(mkb)) => {
                        magical = Some(amount)
                    }
                    _ => {}
                }
            }
        }
        if magical.is_some() {
            break;
        }
        a.step(1);
    }
    assert_eq!(
        magical,
        Some(bota_core::mitigate(
            src_i("item_monkey_king_bar", "bonus_chance_damage_illu"),
            DamageKind::Magical,
            tgt_st.armor,
            tgt_st.magic_resist_bp
        ))
    );
    assert!(!physical.is_empty());
    let expected = illusion_physical_range(il_st, tgt_st);
    assert!(physical.iter().all(|d| expected.contains(d)));
}

fn illusion_physical_range(
    attacker: crate::game::Stats,
    target: crate::game::Stats,
) -> std::ops::RangeInclusive<i32> {
    let mit_p = |damage| {
        bota_core::Damage::whole(damage)
            .basis_points(bota_core::ILLUSION_DEALT_BP)
            .mitigate(DamageKind::Physical, target.armor, target.magic_resist_bp)
            .floor()
    };
    mit_p(attacker.damage)..=mit_p(attacker.damage + attacker.damage_spread)
}

// 10. Crella's Crozier (restoration redirect, movement steal, ghost, refresh/expiry)
fn crozier_heal_trial(
    amplified: bool,
    missing: Option<u16>,
    cast_heal: bool,
) -> (i32, Option<i32>) {
    let mut a = Arena::new();
    a.give(0, "item_crellas_crozier");
    a.give(2, "item_mekansm");
    if amplified {
        a.give(2, "item_sange");
    }
    a.set_pools(0, 10, 100);
    a.set_pools(2, if missing.is_some() { 100 } else { 25 }, 100);
    a.use_first(0);
    a.step(src_ticks("item_crellas_crozier", "interval") - 3);
    if let Some(amt) = missing.filter(|m| *m > 0) {
        a.damage(2, Target::None, amt, DamageKind::Pure);
    } else {
        a.step(1);
    }
    let before = a.hp(0);
    if cast_heal {
        a.use_first(2);
    } else {
        a.step(1);
    }
    let healed = a.healed(a.heroes[2], "item_mekansm").map(|(h, _)| h);
    a.step(1);
    (a.hp(0) - before, healed)
}

#[test]
fn crozier_restoration_reduction_redirection_overheal_and_regen() {
    let mut a = Arena::new();
    a.give(0, "item_crellas_crozier");
    a.give(2, "item_mekansm");
    a.set_pools(2, 25, 100);
    a.use_first(2);
    let requested = src_i("item_mekansm", "heal_amount");
    assert_eq!(
        a.healed(a.heroes[2], "item_mekansm").unwrap().0,
        requested * (100 - src_i("item_crellas_crozier", "health_steal")) / 100,
    );

    let redirected = src_i("item_crellas_crozier", "active_health_steal");
    for amplified in [false, true] {
        let amp = if amplified {
            src_i("item_sange", "hp_regen_amp")
        } else {
            0
        };
        let (ctrl, _) = crozier_heal_trial(amplified, None, false);
        let (coll, healed) = crozier_heal_trial(amplified, None, true);
        assert_eq!(
            healed.unwrap(),
            requested * (100 + amp) * (100 - redirected) / 10_000,
        );
        assert_near(
            (coll - ctrl).into(),
            (requested * (100 + amp) * redirected / 10_000).into(),
            1,
        );
        for missing in [0u16, 10] {
            let (ctrl, _) = crozier_heal_trial(amplified, Some(missing), false);
            let (coll, healed) = crozier_heal_trial(amplified, Some(missing), true);
            assert_eq!(healed.is_some(), missing > 0);
            assert_near(
                (coll - ctrl).into(),
                (i32::from(missing) * redirected / (100 - redirected)).into(),
                1,
            );
        }
    }

    let period = src_ticks("item_crellas_crozier", "interval");
    let regen_trial = |active: bool, full: bool| {
        let mut r = Arena::new();
        r.give(2, "item_headdress");
        let per_tick = r.stats(2).hp_regen;
        r.give(0, "item_crellas_crozier");
        r.set_pools(0, 10, 100);
        r.set_pools(2, if full { 100 } else { 25 }, 100);
        let before = r.hp(0);
        if active {
            r.use_first(0);
        } else {
            r.step(1);
        }
        r.step(period);
        (per_tick, r.hp(0) - before)
    };
    for full in [false, true] {
        let ((per_tick, ctrl), (_, coll)) = (regen_trial(false, full), regen_trial(true, full));
        let exp = if full {
            0
        } else {
            i64::from(per_tick.raw) * i64::from(period) * i64::from(redirected)
                / (100 * i64::from(Fixed::ONE.raw))
        };
        assert_near((coll - ctrl).into(), exp, 1);
    }
}

#[test]
fn crozier_movement_steal_stacks_sharing_radius_snapshot_and_immunity() {
    let def = item_def(id("item_crellas_crozier")).unwrap();
    let steal = def.modifiers.iter().find_map(|m| m.movement_steal).unwrap();
    let (buff, debuff) = (
        def.modifiers[usize::from(steal.buff)].effect,
        def.modifiers[usize::from(steal.debuff)].effect,
    );

    let mut a = Arena::new();
    a.give(0, "item_crellas_crozier");
    a.use_first(0);
    assert_eq!((a.stacks(0, buff), a.stacks(2, debuff)), (Some(1), Some(1)));
    let ms1 = a.stats(0).move_speed;
    a.step(steal.period);
    assert_eq!((a.stacks(0, buff), a.stacks(2, debuff)), (Some(2), Some(2)));
    assert!(a.stats(0).move_speed > ms1);

    let mut b = Arena::new();
    b.give(0, "item_crellas_crozier");
    b.give(1, "item_crellas_crozier");
    b.use_first(0);
    b.use_first(1);
    let debuffs: Vec<_> = b
        .world
        .modifiers
        .get(b.heroes[2])
        .unwrap()
        .active()
        .filter(|m| m.kind.effect_id() == debuff)
        .collect();
    assert_eq!((debuffs.len(), debuffs[0].kind.stacks()), (1, Some(2)));

    for immune in [false, true] {
        let mut c = Arena::new();
        c.give(0, "item_crellas_crozier");
        if immune {
            c.spell_immune(0, Target::Unit(wire_id(c.heroes[2])), 1000);
        }
        c.use_first(0);
        for _ in 0..=steal.period {
            assert_eq!(c.has_effect(2, debuff), !immune);
            c.step(1);
        }
    }

    let mut d = Arena::new();
    d.give(0, "item_crellas_crozier");
    d.give(0, "item_chasm_stone");
    let bonus = item_def(id("item_chasm_stone")).unwrap().carried.aoe_bonus;
    d.teleport(2, d.pos(0) + pt(steal.radius + bonus / 2, 0));
    d.use_first(0);
    assert_eq!(d.stacks(2, debuff), Some(1));
    d.swap(0, 1, rules::INVENTORY_SLOTS as u8);
    d.step(steal.period);
    assert_eq!(d.stacks(2, debuff), Some(2));
    d.cheat(0, Cheat::Refresh);
    d.use_first(0);
    d.step(steal.period);
    assert_eq!(d.stacks(2, debuff), Some(2));
}

#[test]
fn crozier_ghost_form_shared_cooldown_and_same_tick_ordering() {
    let mut a = Arena::new();
    a.give(0, "item_crellas_crozier");
    a.set_pools(0, 50, 100);
    let mr_bp = a.stats(0).magic_resist_bp;
    a.use_first(0);
    assert!(a.has_effect(0, EffectId::GHOST_FORM));
    let h0 = wire_id(a.heroes[0]);
    let dmg = |x: &Arena| {
        x.events.iter().find_map(|e| match e.kind() {
            EventKind::Damaged { target, amount, .. } if target == h0 => Some(amount),
            _ => None,
        })
    };
    a.damage(0, Target::None, 100, DamageKind::Physical);
    assert_eq!(dmg(&a), None);
    let vuln = -src_i("item_crellas_crozier", "extra_spell_damage_percent");
    a.damage(0, Target::None, 100, DamageKind::Magical);
    let exp = 100_i64 * i64::from(rules::NOMINAL_BP - mr_bp) * i64::from(100 + vuln)
        / (100 * i64::from(rules::NOMINAL_BP));
    assert_eq!(dmg(&a), Some(exp as i32));
    a.spell_immune(0, Target::None, rules::TICKS_PER_SECOND);
    a.step(1);
    a.damage(0, Target::None, 100, DamageKind::Physical);
    assert!(dmg(&a).is_some_and(|d| d > 0));
    let collector = item_def(id("item_crellas_crozier"))
        .unwrap()
        .modifiers
        .iter()
        .find(|m| m.collection_period.is_some())
        .unwrap()
        .effect;
    assert!(a.has_effect(0, collector));

    let mut b = Arena::new();
    b.give(0, "item_crellas_crozier");
    b.give(0, "item_ghost");
    b.use_first(0);
    assert!(
        b.item_cd(0, 1) > 0 && b.try_order(0, None, use_ord(1)) == vec![RejectReason::OnCooldown]
    );
    b.cheat(0, Cheat::Refresh);
    b.use_slot(0, 1);
    assert!(
        b.item_cd(0, 0) > 0 && b.try_order(0, None, use_ord(0)) == vec![RejectReason::OnCooldown]
    );

    let exp_heal = src_i("item_mekansm", "heal_amount")
        * (100 - src_i("item_crellas_crozier", "active_health_steal"))
        / 100;
    let mut exercised = false;
    for idle in 0..8 {
        let mut c = Arena::new();
        c.give(0, "item_crellas_crozier");
        c.give(2, "item_mekansm");
        c.set_pools(2, 25, 100);
        c.step(idle);
        let tick = c.world.tick;
        let events = c.world.advance_trusted(&[
            Command {
                slot: SlotId(0),
                unit: None,
                order: use_ord(0),
                queue: false,
                seq: tick,
            },
            Command {
                slot: SlotId(2),
                unit: None,
                order: use_ord(0),
                queue: false,
                seq: tick + 2,
            },
        ]);
        let u = events.iter().position(|e| matches!(e.kind(), EventKind::ItemUsed { item, .. } if item == id("item_crellas_crozier")));
        let h = events.iter().enumerate().find_map(|(i, e)| match e.kind() {
            EventKind::Healed {
                amount,
                inflictor: Some(Inflictor::Item(k)),
                ..
            } if k == id("item_mekansm") => Some((i, amount)),
            _ => None,
        });
        if let (Some(ui), Some((hi, amt))) = (u, h)
            && ui < hi
        {
            exercised = true;
            assert_eq!(amt, exp_heal);
        }
    }
    assert!(exercised);
}

#[test]
fn crozier_recast_phase_and_expiry_boundary_behavior() {
    let period = src_ticks("item_crellas_crozier", "interval");
    let duration = src_ticks("item_crellas_crozier", "duration");
    let def = item_def(id("item_crellas_crozier")).unwrap();
    let collector = def
        .modifiers
        .iter()
        .find(|m| m.collection_period.is_some())
        .unwrap()
        .effect;
    let debuff = def.modifiers[usize::from(
        def.modifiers
            .iter()
            .find_map(|m| m.movement_steal)
            .unwrap()
            .debuff,
    )]
    .effect;
    let pending = src_i("item_mekansm", "heal_amount")
        * src_i("item_crellas_crozier", "active_health_steal")
        / 100;

    let recast_trial = |with_heal: bool| -> (i32, u32) {
        let mut a = Arena::new();
        a.give(0, "item_crellas_crozier");
        a.give(2, "item_mekansm");
        a.set_pools(0, 10, 100);
        a.set_pools(2, 25, 100);
        a.use_first(0);
        let started = a.world.tick;
        if with_heal {
            a.use_first(2);
        } else {
            a.step(1);
        }
        a.step(period / 2 - 1);
        a.cheat(0, Cheat::Refresh);
        a.set_pools(0, 10, 100);
        a.use_first(0);
        while a.world.tick - started <= period {
            if let Some((amt, _)) = a.healed(a.heroes[0], "item_crellas_crozier") {
                return (amt, a.world.tick - started);
            }
            a.step(1);
        }
        panic!("refresh lost collection phase");
    };
    let ((ctrl, ctrl_at), (healed, healed_at)) = (recast_trial(false), recast_trial(true));
    assert_eq!((ctrl_at, healed_at), (period, period));
    assert_near((healed - ctrl).into(), pending.into(), 1);

    let mut b = Arena::new();
    b.give(0, "item_crellas_crozier");
    b.use_first(0);
    b.cheat(0, Cheat::Refresh);
    b.use_first(0);
    assert_eq!(b.stacks(2, debuff), Some(1));

    let expiry_trial = |with_heal: bool, refreshed: bool| -> (i32, bool) {
        let mut a = Arena::new();
        a.give(0, "item_crellas_crozier");
        a.give(2, "item_mekansm");
        a.set_pools(0, 10, 100);
        a.set_pools(2, 25, 100);
        a.use_first(0);
        if refreshed {
            a.step(period / 2);
            a.cheat(0, Cheat::Refresh);
            a.set_pools(0, 10, 100);
            a.set_pools(2, 25, 100);
            a.use_first(0);
        }
        a.step(duration - 2);
        let before = a.hp(0);
        if with_heal {
            a.use_first(2);
        } else {
            a.step(1);
        }
        a.step(1);
        (a.hp(0) - before, a.has_effect(0, collector))
    };
    let ((c0, _), (h0, act0)) = (expiry_trial(false, false), expiry_trial(true, false));
    assert!(!act0);
    assert_near((h0 - c0).into(), pending.into(), 1);
    let ((c1, _), (h1, act1)) = (expiry_trial(false, true), expiry_trial(true, true));
    assert!(!act1 && h1 == c1);
}

/// Two allied Shadow Fiends far from either fountain, the second hurt and drained.
fn allies_apart(apart: i32) -> (World, Entity, Entity) {
    use super::runes::{hero, place, rune_match};
    let mut world = rune_match(&[Team::Radiant, Team::Radiant, Team::Dire]);
    let (one, ally) = (hero(&world, 0), hero(&world, 1));
    place(&mut world, one, Vec2::from_ints(7000, 9000));
    place(&mut world, ally, Vec2::from_ints(7000 + apart, 9000));
    super::support::run(&mut world, 3);
    world.health.get_mut(ally).expect("hp").hp = Fixed::from_int(10);
    world.mana.get_mut(ally).expect("mana").mana = Fixed::ZERO;
    (world, one, ally)
}

fn use_first_slot_on(world: &mut World, on: Entity) {
    super::support::advance_validated(
        world,
        None,
        Order::Use {
            slot: ItemSlot(0),
            target: Target::Unit(wire_id(on)),
        },
    );
}

/// A lotus aimed at an ally edge to edge within its 400 reach, its centre farther, is eaten:
/// the walk-in measured hulls and the eating once measured centres, so it stood and refused.
#[test]
fn a_great_lotus_reaches_an_ally_whose_hull_is_within_400() {
    let (mut world, one, ally) = allies_apart(430);
    assert!(
        world.within_reach(one, ally, rules::units(400)),
        "the ally's hull is within the lotus' 400"
    );
    world.inventory.get_mut(one).expect("a bag").slots[0] =
        Some(super::support::fresh_stack(ItemId::GREAT_HEALING_LOTUS, 1));
    use_first_slot_on(&mut world, ally);
    super::support::run(&mut world, 2);
    let hp = world.health.get(ally).expect("hp").hp.to_int();
    assert!(hp >= 400, "the ally ate the lotus: {hp} health");
    assert!(
        world.inventory.get(one).expect("a bag").slots[0].is_none(),
        "the lotus' one charge is spent"
    );
}

fn drinks_bottle(world: &World, on: Entity) -> bool {
    super::support::carries(
        world,
        on,
        bota_core::ModifierKind::BottleRegeneration {
            hp_per_tick: 0,
            mana_per_tick: 0,
        },
    )
}

/// A Bottle aimed at an ally out of its 350 reach walks in and is drunk; it once went off on
/// the spot and was refused.
#[test]
fn a_bottle_aimed_at_a_distant_ally_walks_in_and_is_drunk() {
    let (mut world, one, ally) = allies_apart(600);
    super::support::hand_item(&mut world, one, ItemId::BOTTLE, 3);
    use_first_slot_on(&mut world, ally);
    let mut drunk = false;
    for _ in 0..90 {
        super::support::run(&mut world, 1);
        if drinks_bottle(&world, ally) {
            drunk = true;
            break;
        }
    }
    assert!(drunk, "the ally drinks after the walk-in");
    assert_eq!(
        super::support::slot_of(&world, one, 0)
            .expect("the bottle stays")
            .charges,
        2,
        "one charge spent"
    );
}

/// The Bottle's 350 is measured edge to edge, as every walk-in is.
#[test]
fn a_bottle_reaches_an_ally_whose_hull_is_within_350() {
    let (mut world, one, ally) = allies_apart(380);
    assert!(world.within_reach(one, ally, rules::units(350)));
    super::support::hand_item(&mut world, one, ItemId::BOTTLE, 3);
    use_first_slot_on(&mut world, ally);
    super::support::run(&mut world, 1);
    assert!(
        drinks_bottle(&world, ally),
        "drunk from 380 centre to centre"
    );
    assert_eq!(world.pos(one), Some(Vec2::from_ints(7000, 9000)), "no walk");
}

/// A Bottle drink's ticks add up to its whole 110 health and 60 mana, short by less than a raw
/// unit a tick: per-tick hundredths once came to 109.35 and 59.94 over the 81 ticks.
#[test]
fn a_bottle_drinks_ticks_add_up_to_its_whole_restore() {
    let (mut world, one, _ally) = allies_apart(600);
    super::support::hand_item(&mut world, one, ItemId::BOTTLE, 3);
    super::support::advance_validated(
        &mut world,
        None,
        Order::Use {
            slot: ItemSlot(0),
            target: Target::None,
        },
    );
    let drink = world
        .modifiers
        .get(one)
        .and_then(|on| {
            on.active().find_map(|held| match held.kind {
                bota_core::ModifierKind::BottleRegeneration {
                    hp_per_tick,
                    mana_per_tick,
                } => Some((hp_per_tick, mana_per_tick)),
                _ => None,
            })
        })
        .expect("drinking");
    let ticks = i64::from(src_ticks("item_bottle", "restore_time"));
    for (per_tick, whole) in [
        (drink.0, src_i("item_bottle", "health_restore")),
        (drink.1, src_i("item_bottle", "mana_restore")),
    ] {
        let total = i64::from(per_tick) * ticks;
        let wanted = i64::from(whole) << Fixed::FRAC_BITS;
        assert!(
            (wanted..wanted + ticks).contains(&total),
            "{whole} over {ticks} ticks comes to {total} raw against {wanted}"
        );
    }
}

mod neutral_artifact_runtime {
    use bota_core::item_by_key;
    use bota_proto::{AbilityId, DamageKind, Inflictor, SlotId, Team, Vec2};

    use super::super::neutral_items::{DIRE, RADIANT, duel_world, hero_of, start_game};
    use super::super::support::{a_creep_at, run};
    use crate::game::{Entity, ItemStack, NeutralSlot, World};

    fn equip(world: &mut World, hero: Entity, slot: SlotId, artifact: &str, enchantment: &str) {
        let stack = |key: &str| {
            let id = item_by_key(key).unwrap_or_else(|| panic!("missing {key}"));
            let mut stack = ItemStack::granted(id, slot, world.tick, 0);
            stack.level = 1;
            stack
        };
        let (artifact, enchantment) = (stack(artifact), stack(enchantment));
        world.inventory.get_mut(hero).expect("bag").neutral = Some(NeutralSlot {
            artifact,
            enchantment,
            tier: 1,
        });
        world.settle();
    }

    /// Radiant's and Dire's heroes 200 apart, the game started.
    fn duel() -> (World, Entity, Entity) {
        let mut world = duel_world(true, 211);
        start_game(&mut world);
        let (rad, dire) = (hero_of(&world, RADIANT), hero_of(&world, DIRE));
        let at = world.pos(rad).expect("rad pos");
        world.transform.get_mut(dire).expect("dire").pos = at + Vec2::from_ints(200, 0);
        world.settle();
        (world, rad, dire)
    }

    fn hp(world: &World, unit: Entity) -> i32 {
        world.health.get(unit).expect("hp").hp.to_int()
    }

    /// Health 200 pure spell damage from `source` takes off `target`, as its damage event tells it.
    fn spell_damage(world: &mut World, source: Entity, target: Entity) -> i32 {
        world.push_hit(
            Some(source),
            target,
            200,
            DamageKind::Pure,
            Some(Inflictor::Ability(AbilityId::LAGUNA_BLADE)),
        );
        super::super::hero_harness::damage_on(&world.advance_trusted(&[]), target)
    }

    /// Partisan's Brand raises spell damage on a player-controlled target by 7% and nothing
    /// else: it once raised every outgoing damage, attacks and spells on lane creeps included.
    #[test]
    fn partisans_brand_raises_only_spell_damage_on_player_controlled_targets() {
        let (mut world, rad, dire) = duel();
        let beside = world.pos(rad).expect("rad pos") + Vec2::from_ints(0, 200);
        let creep = a_creep_at(&mut world, Team::Dire, beside);
        let plain_hero = spell_damage(&mut world, rad, dire);
        let plain_creep = spell_damage(&mut world, rad, creep);
        equip(
            &mut world,
            rad,
            RADIANT,
            "item_partisans_brand",
            "item_enhancement_vital",
        );
        assert_eq!(
            world.stats.get(rad).expect("stats").physical_amp_bp,
            bota_core::rules::NOMINAL_BP,
            "attacks are not raised"
        );
        let branded = spell_damage(&mut world, rad, dire);
        assert_eq!((plain_hero, plain_creep), (200, 200), "200 Pure");
        assert_eq!(branded, 214, "7% more on a hero");
        let creep_branded = spell_damage(&mut world, rad, creep);
        assert_eq!(creep_branded, 200, "a lane creep is no player's");
    }

    /// Dandelion Amulet's 300 magic block scales with Dormant Curio Artifact Potency (+30% -> 390),
    /// while Evolved does not boost neutral artifacts (Dota 7.42a).
    #[test]
    fn dandelion_amulet_block_grows_with_artifact_potency() {
        for (curio_pct, blocks_all) in [(0, false), (30, true)] {
            let (mut world, rad, dire) = duel();
            if curio_pct > 0 {
                world
                    .neutral_items_rt
                    .curio_boost
                    .push((RADIANT, curio_pct));
            }
            equip(
                &mut world,
                rad,
                RADIANT,
                "item_dandelion_amulet",
                "item_enhancement_vital",
            );
            let before = hp(&world, rad);
            world.push_hit(Some(dire), rad, 420, DamageKind::Magical, None);
            run(&mut world, 1);
            let resist = world.stats.get(rad).expect("stats").magic_resist_bp;
            let after_resist =
                420 * (bota_core::rules::NOMINAL_BP - resist) / bota_core::rules::NOMINAL_BP;
            assert!(after_resist > 300 && after_resist < 390, "{after_resist}");
            assert_eq!(
                hp(&world, rad) == before,
                blocks_all,
                "curio_pct={curio_pct}"
            );
        }
    }

    /// Ceremonial Robe's aura lowers enemy magic resistance by 10%, scaling with Dormant Curio
    /// Artifact Potency (+30% -> 13%).
    #[test]
    fn ceremonial_robe_aura_grows_with_artifact_potency() {
        let lowered = |curio_pct: i32| {
            let (mut world, rad, dire) = duel();
            if curio_pct > 0 {
                world
                    .neutral_items_rt
                    .curio_boost
                    .push((RADIANT, curio_pct));
            }
            let before = world.stats.get(dire).expect("stats").magic_resist_bp;
            equip(
                &mut world,
                rad,
                RADIANT,
                "item_ceremonial_robe",
                "item_enhancement_vital",
            );
            run(&mut world, 2);
            before - world.stats.get(dire).expect("stats").magic_resist_bp
        };
        let (plain, curio) = (lowered(0), lowered(30));
        assert!(plain > 0);
        assert!(
            curio > plain,
            "Dormant Curio lowers more: plain {plain}, curio {curio}"
        );
    }

    fn toy_wait(world: &World, hero: Entity) -> u32 {
        world
            .inventory
            .get(hero)
            .expect("bag")
            .neutral
            .as_ref()
            .expect("neutral")
            .artifact
            .damage_mute
    }

    /// Tumbler's Toy is disabled for three seconds by damage from an enemy hero, and not by a
    /// lane creep's; it once answered to no damage at all.
    #[test]
    fn tumblers_toy_waits_three_seconds_after_damage_from_an_enemy_hero() {
        let (mut world, rad, dire) = duel();
        equip(
            &mut world,
            rad,
            RADIANT,
            "item_pogo_stick",
            "item_enhancement_vital",
        );
        let beside = world.pos(rad).expect("rad pos") + Vec2::from_ints(0, 150);
        let creep = a_creep_at(&mut world, Team::Dire, beside);
        world.push_hit(Some(creep), rad, 20, DamageKind::Physical, None);
        run(&mut world, 1);
        assert_eq!(toy_wait(&world, rad), 0, "a creep's blow disables nothing");
        world.push_hit(Some(dire), rad, 20, DamageKind::Physical, None);
        run(&mut world, 1);
        let wait = toy_wait(&world, rad);
        assert_eq!(
            wait,
            3 * bota_core::rules::TICKS_PER_SECOND,
            "an enemy hero's blow disables it for three seconds"
        );
        world.set_order(dire, crate::game::UnitOrder::Stand);
        run(&mut world, 3 * bota_core::rules::TICKS_PER_SECOND);
        assert_eq!(
            toy_wait(&world, rad),
            0,
            "the neutral item's damage mute expires"
        );
    }

    fn cast_range_and_max_hp(world: &World, hero: Entity) -> (i32, i32) {
        let stats = world.stats.get(hero).expect("stats");
        (stats.cast_range_bonus, stats.max_hp.to_int())
    }

    /// Helm of the Hivemind gives its wearer 120 cast range and 80 more, and 8% less maximum
    /// health, for every assimilated hero of both teams, itself included. It once gave a flat
    /// +80 ally aura instead.
    #[test]
    fn helm_of_the_hivemind_grows_with_every_assimilated_hero_of_both_teams() {
        let (mut world, rad, dire) = duel();
        let (base_range, base_hp) = cast_range_and_max_hp(&world, rad);
        let (dire_range, _) = cast_range_and_max_hp(&world, dire);
        equip(
            &mut world,
            rad,
            RADIANT,
            "item_helm_of_the_hivemind",
            "item_enhancement_vital",
        );
        run(&mut world, 1);
        let (one_range, one_hp) = cast_range_and_max_hp(&world, rad);
        assert_eq!(one_range - base_range, 120 + 80, "one assimilated");
        assert_eq!(one_hp, base_hp * 92 / 100, "one assimilated");
        assert_eq!(
            cast_range_and_max_hp(&world, dire).0,
            dire_range,
            "a hero without the helm gains nothing"
        );

        equip(
            &mut world,
            dire,
            DIRE,
            "item_helm_of_the_hivemind",
            "item_enhancement_vital",
        );
        run(&mut world, 1);
        let (two_range, two_hp) = cast_range_and_max_hp(&world, rad);
        assert_eq!(two_range - base_range, 120 + 2 * 80, "two assimilated");
        assert_eq!(two_hp, base_hp * 84 / 100, "two assimilated");
        assert_eq!(
            cast_range_and_max_hp(&world, dire).0 - dire_range,
            120 + 2 * 80,
            "the enemy wearer counts both too"
        );
    }
}

/// Blood Magic pays a spell's mana cost in health, so Spellslinger recovers none of it; the
/// nominal cost once reached Spellslinger and refunded mana that was never spent.
#[test]
fn spellslinger_recovers_nothing_of_a_cost_blood_magic_paid_in_health() {
    use bota_proto::AbilityId;
    let mut fx = super::hero_harness::HeroTestFixture::new(HeroId::DARK_SEER, 400);
    let hero = fx.hero;
    let skills: Vec<u8> = fx
        .world
        .abilities
        .get(hero)
        .expect("book")
        .slots
        .iter()
        .map(|slot| u8::from(slot.id == AbilityId::SURGE).max(slot.level))
        .collect();
    fx.set_level_and_skills(hero, 6, &skills);
    fx.world
        .abilities
        .get_mut(hero)
        .expect("book")
        .slots
        .push(crate::game::AbilityState {
            id: AbilityId::BLOOD_MAGIC,
            level: 1,
            cooldown: 0,
            auto_cast: false,
        });
    let slot = fx.world.owner.get(hero).copied().unwrap_or(SlotId(0));
    let grant = |id: ItemId| {
        let mut stack = crate::game::ItemStack::granted(id, slot, 0, 0);
        stack.level = 1;
        stack
    };
    fx.world.inventory.get_mut(hero).expect("bag").neutral = Some(crate::game::NeutralSlot {
        artifact: grant(id("item_spellslinger")),
        enchantment: grant(id("item_enhancement_vital")),
        tier: 1,
    });
    fx.world.refresh_stats();
    fx.world.settle();
    let surge = fx
        .world
        .abilities
        .get(hero)
        .expect("book")
        .slots
        .iter()
        .position(|slot| slot.id == AbilityId::SURGE)
        .expect("Surge") as u8;
    assert!(
        fx.world.ability_mana_cost(hero, AbilityId::SURGE, 1) > 0,
        "Surge costs mana"
    );
    let hp_before = fx.world.health.get(hero).expect("hp").hp;
    fx.cast(0, surge, Target::Unit(wire_id(hero)));
    fx.step(20);
    assert!(
        fx.world.health.get(hero).expect("hp").hp < hp_before,
        "Blood Magic paid Surge in health"
    );
    assert!(
        fx.world.neutral_items_rt.spellslingers.is_empty(),
        "no mana was used, so none is recovered"
    );
}
