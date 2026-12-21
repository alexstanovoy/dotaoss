//! The last body of every seat's hero and courier, kept for as long as the
//! seat has no other of the kind in view.

use dotaoss_proto::{EffectId, EntityId, SlotId, UnitKind, UnitView, WorldView};

use crate::session::tracks::copy_unit_view;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum BodyRole {
    PrimaryHero,
    SecondaryHero,
    Kind(UnitKind),
}

fn is_illusion(unit: &UnitView) -> bool {
    unit.effects
        .iter()
        .any(|effect| effect.id == EffectId::ILLUSION)
}

fn classify_role(view: &WorldView, unit: &UnitView, prior: Option<BodyRole>) -> BodyRole {
    if unit.kind != UnitKind::Hero {
        return BodyRole::Kind(unit.kind);
    }
    if is_illusion(unit) {
        return BodyRole::SecondaryHero;
    }
    match unit.owner.and_then(|slot| view.player(slot)?.unit) {
        Some(primary) if primary == unit.id => BodyRole::PrimaryHero,
        Some(_) => BodyRole::SecondaryHero,
        None if prior == Some(BodyRole::PrimaryHero)
            || view.viewer.is_none_or(|viewer| viewer == unit.team) =>
        {
            BodyRole::PrimaryHero
        }
        None => BodyRole::SecondaryHero,
    }
}

/// A unit as last seen, and the tick it was.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Remembered {
    pub tick: u32,
    pub role: BodyRole,
    pub unit: UnitView,
}

/// Owned units out of view: at most one unseen body per seat and role.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct BodyMemory {
    /// Sorted by id.
    bodies: Vec<Remembered>,
}

impl BodyMemory {
    /// Takes in a snapshot: refreshes every owned unit in view and drops the
    /// remembered bodies their seat has replaced.
    pub(crate) fn fold(&mut self, view: &WorldView) {
        let owned = || view.units.iter().filter(|unit| unit.owner.is_some());
        let mut shown: Vec<(Option<SlotId>, BodyRole)> = owned()
            .map(|unit| {
                let prior = self.get(unit.id).map(|held| held.role);
                (unit.owner, classify_role(view, unit, prior))
            })
            .collect();
        shown.sort_unstable();
        shown.dedup();
        self.bodies.retain(|held| {
            if held.role == BodyRole::PrimaryHero
                && held
                    .unit
                    .owner
                    .and_then(|slot| view.player(slot)?.unit)
                    .is_some_and(|primary| primary != held.unit.id)
            {
                return false;
            }
            if view.unit(held.unit.id).is_some() {
                return true;
            }
            match held.role {
                BodyRole::PrimaryHero | BodyRole::Kind(UnitKind::Courier) => {
                    shown.binary_search(&(held.unit.owner, held.role)).is_err()
                }
                BodyRole::SecondaryHero | BodyRole::Kind(_) => true,
            }
        });
        // Sorted by id, as the view's units are, so each is found by search.
        self.bodies.sort_unstable_by_key(|held| held.unit.id);
        let known = self.bodies.len();
        for unit in owned() {
            match self.bodies[..known].binary_search_by_key(&unit.id, |held| held.unit.id) {
                Ok(at) => {
                    let role = classify_role(view, unit, Some(self.bodies[at].role));
                    self.bodies[at].tick = view.tick.index();
                    self.bodies[at].role = role;
                    copy_unit_view(&mut self.bodies[at].unit, unit);
                }
                Err(_) => self.bodies.push(Remembered {
                    tick: view.tick.index(),
                    role: classify_role(view, unit, None),
                    unit: unit.clone(),
                }),
            }
        }
        self.bodies.sort_unstable_by_key(|held| held.unit.id);
        self.keep_latest_unseen(view);
    }

    /// Of the bodies out of view, keeps one per seat and role: the one seen
    /// last. A stream that shows a seat many bodies of a kind, then none,
    /// would otherwise leave every one of them remembered.
    fn keep_latest_unseen(&mut self, view: &WorldView) {
        let mut unseen: Vec<usize> = (0..self.bodies.len())
            .filter(|&at| view.unit(self.bodies[at].unit.id).is_none())
            .collect();
        let key = |at: &usize| {
            let held = &self.bodies[*at];
            (held.unit.owner, held.role, held.tick, held.unit.id)
        };
        unseen.sort_unstable_by_key(key);
        let mut stale = vec![false; self.bodies.len()];
        for pair in unseen.windows(2) {
            let (older, newer) = (&self.bodies[pair[0]], &self.bodies[pair[1]]);
            stale[pair[0]] = older.unit.owner == newer.unit.owner && older.role == newer.role;
        }
        let mut at = 0;
        self.bodies.retain(|_| {
            at += 1;
            !stale[at - 1]
        });
    }

    pub(crate) fn get(&self, id: EntityId) -> Option<&Remembered> {
        let at = self
            .bodies
            .binary_search_by_key(&id, |held| held.unit.id)
            .ok()?;
        self.bodies.get(at)
    }

    /// The canonical hero body last kept for a seat.
    pub(crate) fn hero_of(&self, slot: SlotId) -> Option<EntityId> {
        self.bodies
            .iter()
            .find(|held| held.unit.owner == Some(slot) && held.role == BodyRole::PrimaryHero)
            .map(|held| held.unit.id)
    }

    /// The courier body last kept for a seat.
    pub(crate) fn courier_of(&self, slot: SlotId) -> Option<EntityId> {
        self.bodies
            .iter()
            .find(|held| {
                held.unit.owner == Some(slot) && held.role == BodyRole::Kind(UnitKind::Courier)
            })
            .map(|held| held.unit.id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dotaoss_proto::{
        Angle, Attributes, EffectId, EffectView, Fixed, GameSpan, HeroId, PlayerView, StatusFlags,
        Team, Tick, Ticks, Vec2,
    };

    fn hero_unit(idx: u32, slot: SlotId, team: Team, illusion: bool) -> UnitView {
        UnitView {
            activity: Default::default(),
            objective_ready: None,
            deny: None,
            barriers: Vec::new(),
            id: EntityId::new(idx, 1),
            kind: UnitKind::Hero,
            team,
            pos: Vec2::from_ints(100, 100),
            facing: Angle::default(),
            hp: 500,
            max_hp: 500,
            mana: 200,
            max_mana: 200,
            move_speed: Fixed::from_int(300),
            attack_damage: 50,
            attack_damage_min: 50,
            attack_damage_max: 50,
            hp_regen: Fixed::ZERO,
            mana_regen: Fixed::ZERO,
            attack_range: Fixed::from_int(150),
            attack_time: GameSpan::from_millis(1700),
            attack_point: GameSpan::from_millis(300),
            attack_speed: 100,
            attack_speed_fraction: 0,
            armor: Fixed::ZERO,
            magic_resist: Fixed::ZERO,
            status_resist: Fixed::ZERO,
            evasion: Fixed::ZERO,
            collision: Fixed::from_int(24),
            bound: Fixed::from_int(24),
            vision_radius: Some(Fixed::from_int(1800)),
            true_sight_radius: Some(Fixed::ZERO),
            statuses: StatusFlags::default(),
            attributes: Attributes::ZERO,
            primary: None,
            hero: Some(HeroId::PUDGE),
            owner: Some(slot),
            level: 1,
            abilities: Vec::new(),
            items: Vec::new(),
            effects: illusion
                .then_some(EffectView {
                    effective_controls: 0,
                    id: EffectId::ILLUSION,
                    ticks_left: Some(Ticks::new(200)),
                    stacks: None,
                    caster: None,
                    inflictor: None,
                    ticks_total: Some(Ticks::new(200)),
                })
                .into_iter()
                .collect(),
            town_portal: None,
            neutral_creep: None,
            cast: None,
            queue: Vec::new(),
            seen_by: None,
            hit_health: None,
            vision_grant: None,
            cast_rates: None,
            gathering: None,
            lit_for: None,
            forced: None,
            channel: None,
            creep_tier: None,
            action_phase: None,
            ability_layout_epoch: 0,
            active_item: None,
            controllable_by: None,
            is_illusion: false,
            model_team_override: None,
            neutral: None,
            control_host: None,
            template: None,
            summoned_by: None,
            hidden_abilities: Vec::new(),
        }
    }

    fn player(slot: SlotId, team: Team, unit: Option<EntityId>) -> PlayerView {
        PlayerView {
            slot,
            team,
            hero: HeroId::PUDGE,
            unit,
            level: 1,
            xp: 0,
            gold: None,
            stash: None,
            kit: None,
            kills: 0,
            deaths: 0,
            assists: 0,
            respawn_left: Ticks::ZERO,
            creep_score: None,
            seen_at: Some(Tick::new(1)),
            backpack: None,
            bought_back_at: None,
            buyback: None,
            upgrades: None,
            scepter_active: None,
            current_net_worth: None,
            courier_bag: None,
            courier_respawn_left: None,
            reliable_gold: None,
            abandoned: false,
            death_time: None,
            neutral_offer: None,
        }
    }

    #[test]
    fn illusions_never_collapse_into_or_replace_canonical_hero_memory() {
        let mut mem = BodyMemory::default();
        let main_id = EntityId::new(10, 1);
        let ill_id = EntityId::new(5, 1);

        // Tick 10: real hero (id 10) and lower-id illusion (id 5) both visible.
        mem.fold(&WorldView {
            tick: Tick::new(10),
            viewer: Some(Team::Radiant),
            units: vec![
                hero_unit(5, SlotId::of::<0>(), Team::Radiant, true),
                hero_unit(10, SlotId::of::<0>(), Team::Radiant, false),
            ],
            players: vec![player(SlotId::of::<0>(), Team::Radiant, Some(main_id))],
            ..Default::default()
        });
        assert_eq!(mem.hero_of(SlotId::of::<0>()), Some(main_id));

        // Tick 20: real hero dies/leaves view while illusion (id 5) remains in view.
        mem.fold(&WorldView {
            tick: Tick::new(20),
            viewer: Some(Team::Radiant),
            units: vec![hero_unit(5, SlotId::of::<0>(), Team::Radiant, true)],
            players: vec![player(SlotId::of::<0>(), Team::Radiant, Some(main_id))],
            ..Default::default()
        });
        assert!(
            mem.get(main_id).is_some(),
            "canonical hero body stays remembered"
        );
        assert_eq!(mem.hero_of(SlotId::of::<0>()), Some(main_id));

        // Tick 30: illusion also leaves view; hero_of still resolves canonical main hero, never illusion.
        mem.fold(&WorldView {
            tick: Tick::new(30),
            viewer: Some(Team::Radiant),
            units: Vec::new(),
            players: vec![player(SlotId::of::<0>(), Team::Radiant, None)],
            ..Default::default()
        });
        assert_eq!(mem.hero_of(SlotId::of::<0>()), Some(main_id));
        assert_ne!(mem.hero_of(SlotId::of::<0>()), Some(ill_id));
    }

    fn courier_unit(idx: u32, slot: SlotId, team: Team) -> UnitView {
        UnitView {
            kind: UnitKind::Courier,
            hero: None,
            ..hero_unit(idx, slot, team, false)
        }
    }

    #[test]
    fn courier_out_of_view_stays_named_for_its_seat_until_the_seat_shows_another() {
        let mut mem = BodyMemory::default();
        let courier = EntityId::new(30, 1);
        let view = |tick, units| WorldView {
            tick: Tick::new(tick),
            viewer: Some(Team::Radiant),
            units,
            players: vec![player(SlotId::of::<0>(), Team::Radiant, None)],
            ..Default::default()
        };
        mem.fold(&view(
            10,
            vec![courier_unit(30, SlotId::of::<0>(), Team::Radiant)],
        ));
        assert_eq!(mem.courier_of(SlotId::of::<0>()), Some(courier), "in view");

        // The courier falls: no view shows it for the whole wait, however long.
        mem.fold(&view(10_000, Vec::new()));
        assert_eq!(
            mem.courier_of(SlotId::of::<0>()),
            Some(courier),
            "lying dead"
        );
        assert_eq!(mem.courier_of(SlotId::of::<1>()), None, "another seat's");

        let fresh = EntityId::new(31, 1);
        mem.fold(&view(
            20_000,
            vec![courier_unit(31, SlotId::of::<0>(), Team::Radiant)],
        ));
        assert_eq!(mem.courier_of(SlotId::of::<0>()), Some(fresh), "replaced");
    }

    #[test]
    fn ambiguous_disguised_enemy_hero_never_overwrites_canonical_enemy_hero() {
        let mut mem = BodyMemory::default();
        let real_enemy = EntityId::new(20, 1);
        let disguised_copy = EntityId::new(25, 1);

        mem.fold(&WorldView {
            tick: Tick::new(10),
            viewer: Some(Team::Radiant),
            units: vec![hero_unit(20, SlotId::of::<1>(), Team::Dire, false)],
            players: vec![player(SlotId::of::<1>(), Team::Dire, Some(real_enemy))],
            ..Default::default()
        });
        // Enemy spawns illusions so PlayerView.unit is None and EffectId::ILLUSION is withheld.
        mem.fold(&WorldView {
            tick: Tick::new(20),
            viewer: Some(Team::Radiant),
            units: vec![hero_unit(25, SlotId::of::<1>(), Team::Dire, false)],
            players: vec![player(SlotId::of::<1>(), Team::Dire, None)],
            ..Default::default()
        });
        mem.fold(&WorldView {
            tick: Tick::new(30),
            viewer: Some(Team::Radiant),
            units: Vec::new(),
            players: vec![player(SlotId::of::<1>(), Team::Dire, None)],
            ..Default::default()
        });
        assert_eq!(mem.hero_of(SlotId::of::<1>()), Some(real_enemy));
        assert_ne!(mem.hero_of(SlotId::of::<1>()), Some(disguised_copy));
    }
}
