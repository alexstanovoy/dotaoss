//! Preserved DotaOSS-only legacy Death Prophet tests exercising modes outside the VScript oracle
//! (Eldwurm's Edda rank 5, tower structure targeting, and replay projectile visibility).
//!
//! All standard Dota 7.42a gameplay coverage lives in the sibling oracle-verified modules.

use dotaoss_proto::{
    AbilityId as Ab, EffectId as Ef, HeroId, Inflictor, ItemId, ReplayRecord, ServerMsg, Team,
    WorldView,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, SeatSpec, TestServer, arena_offset, east};

use dotaoss_scenarios::helpers::{ab_hits, pvs_pudge, vs_pudge};

#[test]
fn crypt_swarm_casts_at_eldwurms_edda_rank_and_outdamages_rank_four() {
    let dealt = |edda: bool| {
        let (mut s, [d, foe]) = vs_pudge(HeroId::DEATH_PROPHET, 550, 20, &[(Ab::CRYPT_SWARM, 4)]);
        if edda {
            s.hero(d)
                .item(ItemId::ELDWURMS_EDDA)
                .consume_edda(Ab::CRYPT_SWARM);
        }
        let (at, m) = (s.view(foe).pos, s.checkpoint());
        s.hero(d).cast_on(Ab::CRYPT_SWARM, at);
        s.advance(0.75.s());
        ab_hits(&s, d, m, foe, Ab::CRYPT_SWARM)
    };
    assert_eq!((dealt(false), dealt(true)), (vec![238], vec![265]));
}

#[test]
fn exorcism_tower_damage_and_per_spirit_return_heal() {
    let (mut s, [d, _]) = pvs_pudge(HeroId::DEATH_PROPHET, 5000, 6, &[(Ab::EXORCISM, 1)]);
    let tower = s.tower(d, Team::Dire, 1, 1);
    let tpos = s.unit_view(tower).pos;
    s.hero(d).at(east(tpos, -300)).stop();

    let thp0 = s.unit_view(tower).hp;
    s.hero(d).cast(Ab::EXORCISM);
    s.wait_until(4.s(), "Exorcism hits T1", |s| s.unit_view(tower).hp < thp0);
    let hit = thp0 - s.unit_view(tower).hp;
    // Rank 1 spirits roll 62..68. Buildings take half, then the hero-vs-tower
    // multiplier (50%) and 12 armor divide that by a further 1.72.
    let vs_tower = |roll| {
        dotaoss_core::Damage::whole(roll)
            .percent(25)
            .mitigate(
                dotaoss_proto::DamageKind::Physical,
                s.unit_view(tower).armor,
                0,
            )
            .ceil()
    };
    assert!((vs_tower(62)..=vs_tower(68)).contains(&hit), "got {hit}");

    s.advance(3.s());
    s.hero(d).at(ARENA_WEST).stop();
    let max_hp = s.view(d).max_hp;
    s.set_hp(d, max_hp - 300);
    let hp0 = s.view(d).hp;
    s.wait_for_effect_end(d, Ef::EXORCISM, 45.s());
    s.wait_until(12.s(), "spirits heal DP", |s| s.view(d).hp > hp0 + 50);
}

#[test]
fn death_prophet_silence_flight_is_visible_live_and_in_replay() {
    let (mut s, [caster, axe]) = TestServer::builder()
        .arena_defaults()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::DEATH_PROPHET)
                .at(ARENA_WEST)
                .learn(Ab::SILENCE, 1),
            SeatSpec::dire(HeroId::AXE).at(arena_offset(0, 700)),
        ])
        .build();
    let aim = s.view(axe).pos;
    let flying = |v: &WorldView| {
        v.projectiles
            .iter()
            .any(|p| p.inflictor == Some(Inflictor::Ability(Ab::SILENCE)))
    };
    s.hero(caster).cast_on(Ab::SILENCE, aim);
    let live = s.observe_until_within(
        2.5.s(),
        "Silence hits enemy",
        |s| flying(&s.view_of(caster)),
        |s| s.view(axe).has_effect(Ef::DEATH_PROPHET_SILENCE),
    );
    let t_hit = s.game_time();
    let team_r = s
        .project_replay_views(Team::Radiant)
        .iter()
        .take_while(|&(&t, _)| t < t_hit)
        .any(|(_, v)| flying(v));
    let full_r = s
        .replay_records()
        .iter()
        .any(|r| matches!(r, ReplayRecord::Msg(ServerMsg::Spectate(full)) if flying(&full.view)));
    assert!(
        live && full_r && team_r,
        "live={live}, full={full_r}, team={team_r}"
    );
}
