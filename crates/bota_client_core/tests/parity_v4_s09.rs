//! Client-core parity witnesses for the Dota 7.42a build 6997 review (part 09).

use bota_client_core::ItemUseObservation;
use bota_client_core::bot_actions::{
    BotAction, BotActionEffect, BotActionMode, BotActionType, BotActionView, BotActions,
};
use bota_core::item_by_key;
use bota_proto::{
    Angle, Attributes, EntityId, Fixed, HeroId, ItemSlot, NeutralEquipmentView, Order, SlotId,
    StatusFlags, Target, Team, UnitKind, UnitView, Vec2,
};

fn hero_with_neutral(id: EntityId, artifact: bota_proto::ItemId) -> UnitView {
    UnitView {
        activity: Default::default(),
        objective_ready: None,
        deny: None,
        barriers: Vec::new(),
        id,
        kind: UnitKind::Hero,
        team: Team::Radiant,
        pos: Vec2::from_ints(8000, 5000),
        facing: Angle::default(),
        hp: 800,
        max_hp: 800,
        mana: 400,
        max_mana: 400,
        move_speed: Fixed::from_int(300),
        attack_damage: 50,
        attack_range: Fixed::from_int(150),
        attack_time: 1700,
        attack_point: 300,
        attack_speed: 100,
        armor: Fixed::from_int(3),
        magic_resist: Fixed::from_ratio(1, 4),
        collision: Fixed::from_int(24),
        bound: Fixed::from_int(24),
        vision_radius: Some(Fixed::from_int(1800)),
        true_sight_radius: Some(Fixed::ZERO),
        statuses: StatusFlags::default(),
        attributes: Attributes::default(),
        primary: None,
        hero: Some(HeroId::AXE),
        owner: Some(SlotId(0)),
        level: 1,
        abilities: Vec::new(),
        items: vec![None; 9],
        effects: Vec::new(),
        attack_damage_min: 48,
        attack_damage_max: 52,
        hp_regen: Fixed::from_int(2),
        mana_regen: Fixed::from_int(1),
        town_portal: None,
        neutral_creep: None,
        cast: None,
        queue: Vec::new(),
        status_resist: Fixed::ZERO,
        evasion: Fixed::ZERO,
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
        attack_speed_fraction: 0,
        ability_layout_epoch: 0,
        active_item: None,
        controllable_by: None,
        is_illusion: false,
        model_team_override: None,
        neutral: Some(NeutralEquipmentView {
            artifact,
            enchantment: None,
            cooldown_left: 0,
            mana_cost: Some(0),
            active: false,
        }),
        control_host: None,
        template: None,
        summoned_by: None,
    }
}

struct StubView {
    tick: u32,
    unit: UnitView,
    item_use: Option<ItemUseObservation>,
}

impl BotActionView for StubView {
    fn tick(&self) -> u32 {
        self.tick
    }

    fn visible_unit(&self, id: EntityId) -> Option<&UnitView> {
        (self.unit.id == id).then_some(&self.unit)
    }

    fn damage_dealt_at(&self, _id: EntityId) -> Option<u32> {
        None
    }

    fn impacts(&self) -> impl Iterator<Item = bota_client_core::bot_actions::BotActionImpact> {
        std::iter::empty()
    }

    fn item_use_observation(&self, id: EntityId) -> Option<ItemUseObservation> {
        (self.unit.id == id).then_some(self.item_use).flatten()
    }
}

#[test]
fn bot_actions_tracks_neutral_slot_item_activation_and_completion() {
    let artifact = item_by_key("item_metamorphic_mandible").expect("catalogued neutral artifact");
    let hero_id = EntityId {
        idx: 1,
        generation: 1,
    };
    let unit = hero_with_neutral(hero_id, artifact);
    let order = Order::Use {
        slot: ItemSlot::NEUTRAL,
        target: Target::None,
    };

    // S09-44a: BotAction::ordinary must resolve ItemSlot::NEUTRAL via unit.neutral.
    let action = BotAction::ordinary(order, &unit).expect("ordinary item use action");
    assert_eq!(
        action.effect,
        Some(BotActionEffect::Item(artifact)),
        "BotAction::ordinary(ItemSlot::NEUTRAL) must resolve unit.neutral artifact {artifact:?}, got {:?}",
        action.effect
    );

    // S09-44b: BotActions must keep the pending neutral cast alive until the activation is
    // observed, then complete cleanly without stalling or issuing a spurious cancel order.
    let mut actions = BotActions::default();
    actions.bind(Some(hero_id));
    actions
        .request(action, BotActionMode::Replace)
        .expect("enqueue neutral cast");
    let view_start = StubView {
        tick: 10,
        unit: unit.clone(),
        item_use: None,
    };
    assert_eq!(actions.start_ready(&view_start), Some(order));

    let view_pending = StubView {
        tick: 11,
        unit: unit.clone(),
        item_use: None,
    };
    assert_eq!(
        actions.update(&view_pending),
        None,
        "neutral cast still waiting on activation must not fail or emit a stop order"
    );
    assert_eq!(actions.current_type(), BotActionType::UseAbility);

    let view_applied = StubView {
        tick: 12,
        unit,
        item_use: Some(ItemUseObservation {
            tick: 12,
            item: artifact,
        }),
    };
    assert_eq!(
        actions.update(&view_applied),
        None,
        "observed neutral artifact use must finish cleanly without emitting a stop order"
    );
    assert_eq!(
        actions.current_type(),
        BotActionType::Idle,
        "BotActions must return to Idle once the neutral item activation is observed"
    );
}
