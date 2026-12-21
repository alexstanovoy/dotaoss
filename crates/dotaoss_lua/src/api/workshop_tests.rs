use super::guard_tests::{Rig, add_body, treads_item};
use dotaoss_proto::{EffectId, EffectView, Order, RuneKind, RuneView, SeenBy, Team, UnitKind};

#[test]
fn workshop_geometry_projects_lanes_and_reports_passable_ground() {
    let mut rig = Rig::new(|_, _| {});
    rig.run(
        r#"
        local a, b, p = Vector(0,0), Vector(10,0), Vector(4,3)
        local result = PointToLineDistance(a,b,p)
        assert(result.within and result.distance == 3 and result.point.x == 4)
        assert(not PointToLineDistance(a,b,Vector(11,0)).within)
        assert(PointToLineDistance(a,a,p).distance == 5)
        local at = GetLocationAlongLane(LANE_MID, 0.4)
        local along = GetAmountAlongLane(LANE_MID, at)
        assert(math.abs(along.amount - 0.4) < 0.001 and along.distance < 1)
        assert(IsLocationPassable(GetBot():GetLocation()))
        assert(not IsLocationPassable(Vector(-10000,-10000)))
        local bounds = GetWorldBounds()
        assert(bounds[1] < at.x and at.x < bounds[3])
        assert(bounds[2] < at.y and at.y < bounds[4])
    "#,
    )
    .unwrap();
}

#[test]
fn workshop_unit_reads_use_only_current_enemy_observations() {
    let mut rig = Rig::new(|snapshot, own| {
        let bot = snapshot
            .players
            .iter_mut()
            .find(|p| p.unit == Some(own))
            .unwrap();
        bot.net_worth = Some(1234);
        bot.kills = 4;
        let courier = snapshot
            .units
            .iter_mut()
            .find(|known| known.unit.kind == UnitKind::Courier && known.unit.team == Team::Radiant)
            .unwrap();
        courier.unit.items = vec![Some(treads_item(None))];
        add_body(snapshot, own, 501, UnitKind::Hero, Team::Dire, 200);
        add_body(
            snapshot,
            own,
            502,
            UnitKind::CreepNeutral,
            Team::Neutral,
            250,
        );
        let enemy = snapshot
            .units
            .iter_mut()
            .find(|u| u.unit.id.index() == 501)
            .unwrap();
        enemy.last_attack_at = Some(30);
        enemy.unit.items = vec![Some(treads_item(None))];
        enemy.unit.statuses.bits |=
            dotaoss_proto::StatusFlags::HEXED | dotaoss_proto::StatusFlags::MUTED;
        enemy.unit.effects.push(EffectView {
            effective_controls: 0,
            id: EffectId::LION_VOODOO,
            ticks_left: None,
            stacks: None,
            caster: None,
            inflictor: None,
            ticks_total: None,
        });
        let neutral = snapshot
            .units
            .iter_mut()
            .find(|u| u.unit.id.index() == 502)
            .unwrap();
        neutral.unit.neutral_creep = Some(dotaoss_core::NeutralKind::GraniteGolem.id());
    });
    rig.run(r#"
        local bot = GetBot()
        assert(bot:GetNetWorth() == 1234 and bot:GetDifficulty() == DIFFICULTY_UNFAIR)
        assert(GetHeroKills(bot:GetPlayerID()) == 4)
        local courier = GetCourier(0)
        assert(courier:IsCourier() and not courier:IsBuilding())
        assert(bot:GetCourierValue() == GetItemCost('item_power_treads'))
        assert(courier:GetCourierValue() == bot:GetCourierValue())
        assert(GetCourierState(courier) == COURIER_STATE_IDLE)
        assert(#bot:GetNearbyBarracks(10,true) == 0)
        enemy = bot:GetNearbyHeroes(400,true,BOT_MODE_NONE)[1]
        assert(enemy:GetNetWorth() == -1)
        assert(enemy:GetLastAttackTime() == 1 and enemy:IsHexed() and enemy:IsMuted())
        assert(not enemy:IsNightmared() and not enemy:IsBuilding())
        local hasAncient = false
        for _, unit in ipairs(bot:GetNearbyCreeps(400,true)) do hasAncient = hasAncient or unit:IsAncientCreep() end
        assert(hasAncient)
    "#).unwrap();
    rig.hide(501);
    rig.run("assert(enemy:GetNetWorth() == 0 and enemy:GetLastAttackTime() == -1 and not enemy:IsHexed() and not enemy:IsMuted())").unwrap();
}

#[test]
fn workshop_ability_metadata_and_queued_casts_use_received_slots() {
    let mut rig = Rig::new(|snapshot, own| {
        let hero = snapshot
            .units
            .iter_mut()
            .find(|known| known.unit.id == own)
            .unwrap();
        hero.unit.abilities[0].on = true;
    });
    rig.run(r#"
        local bot = GetBot()
        local ability = bot:GetAbilityInSlot(0)
        assert(ability:GetCastPoint() > 0 and ability:GetMaxLevel() == 4)
        assert(bit.band(ability:GetBehavior(), ABILITY_BEHAVIOR_NO_TARGET) ~= 0)
        assert(ability:GetToggleState() and not ability:IsPassive())
        assert(not ability:IsHidden() and not ability:GetAutoCastState() and not ability:IsChanneling())
        assert(ability:GetDamageType() == DAMAGE_TYPE_MAGICAL)
        assert(type(ability:GetSpecialValueFloat('shadowraze_damage')) == 'number')
        bot:ActionQueue_MoveToLocation(Vector(0,0))
        bot:ActionQueue_UseAbility(ability)
        bot:ActionQueue_UseAbilityOnLocation(ability, Vector(1,2))
        bot:ActionQueue_UseAbilityOnEntity(ability, bot)
        assert(bot:NumQueuedActions() == 4)
        local ok, why = pcall(bot.ActionQueue_UseAbilityOnTree, bot, ability, -1)
        assert(not ok and string.find(why, 'unknown tree identity',1,true))
    "#).unwrap();
}

#[test]
fn disabled_chat_validation_and_roshan_desire_use_bounded_values() {
    let mut rig = Rig::new(|_, _| {});
    rig.state.borrow_mut().team_desires.roshan = 0.25;
    rig.run(r#"
        for i = 1,100 do InstallChatCallback(function() error("no input") end) end
        assert(not pcall(InstallChatCallback, {}))
        assert(GetRoshanDesire() == 0.25)
        assert(not IsCMBannedHero('npc_dota_hero_axe'))
        assert(GetShrine(TEAM_RADIANT,0) == nil and not IsItemPurchasedFromSecretShop('item_branches'))
        assert(RollPercentage(100) and not RollPercentage(0))
        assert(GetBot():GetRawOffensivePower() > 0)
    "#).unwrap();
}

#[test]
fn workshop_runes_expose_only_currently_observed_availability_and_type() {
    let mut rig = Rig::new(|_, _| {});
    {
        let mut state = rig.state.borrow_mut();
        let mut snapshot = state.snapshot.take().unwrap();
        snapshot.map = dotaoss_core::map_of(dotaoss_proto::MapId(0));
        snapshot.runes.push(RuneView {
            id: dotaoss_proto::EntityId::new(999, 1),
            pos: snapshot.map.rune_spots[0].at,
            kind: RuneKind::Haste,
            gold: None,
            seen_by: None,
            expires_at: None,
        });
        super::runes::observe(&mut state, &snapshot);
        state.snapshot = Some(snapshot);
    }
    rig.run(
        r#"
        assert(GetRuneType(RUNE_POWERUP_1) == RUNE_HASTE)
        assert(GetRuneStatus(RUNE_POWERUP_1) == RUNE_STATUS_AVAILABLE)
        assert(GetRuneTimeSinceSeen(RUNE_POWERUP_1) == 0)
        assert(type(GetRuneSpawnLocation(RUNE_POWERUP_1).x) == 'number')
        assert(GetRuneTimeSinceSeen(RUNE_POWERUP_2) == -1)
        GetBot():Action_PickUpRune(RUNE_POWERUP_1)
    "#,
    )
    .unwrap();
    let mut state = rig.state.borrow_mut();
    assert!(
        matches!(state.orders[0].unit_order(), Some(Order::Take { target: dotaoss_proto::TakeTarget(id) }) if id.index() == 999)
    );
    let snapshot = state.snapshot.as_mut().unwrap();
    snapshot.runes.clear();
    snapshot.tick += 30;
    for known in &mut snapshot.units {
        known.visible = false;
    }
    drop(state);
    rig.run(
        r#"
        assert(GetRuneType(RUNE_POWERUP_1) == RUNE_INVALID)
        assert(GetRuneStatus(RUNE_POWERUP_1) == RUNE_STATUS_UNKNOWN)
        assert(GetRuneTimeSinceSeen(RUNE_POWERUP_1) == 1)
    "#,
    )
    .unwrap();
}

#[test]
fn a_filtered_client_rejects_full_view_rune_sight_marks() {
    let (_, mut sessions) = super::guard_tests::support::local(&[Team::Radiant, Team::Dire]);
    let session = &mut sessions[0];
    let mut view = session.current().unwrap().clone();
    view.tick = view.tick.saturating_add(dotaoss_proto::Ticks::new(1));
    view.runes.push(RuneView {
        id: dotaoss_proto::EntityId::new(999, 1),
        pos: dotaoss_proto::Vec2::from_ints(4000, 4000),
        kind: RuneKind::Regeneration,
        gold: None,
        seen_by: Some(SeenBy {
            radiant: false,
            dire: true,
        }),
        expires_at: None,
    });
    let error = session
        .ingest(
            dotaoss_proto::ServerMsg::Tick(Box::new(dotaoss_proto::SideRecord::new(
                view.tick,
                Team::Radiant,
                view,
                Vec::new(),
                Vec::new(),
            ))),
            &mut (),
        )
        .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("a side's view says which sides see what")
    );
}
