//! Dota 7.42a (build 6997) conformance tests for the final 4-hero 127/127 sweep closure (Round-11).
use crate::{dota_conformance::workshop_team, support};
use dotaoss_client::IssuedOrder;
use dotaoss_proto::{AbilitySlot, Cheat, HeroId, Order, SlotId, Team};

fn hero(key: &str) -> HeroId {
    dotaoss_core::hero_by_key(key).expect("hero key")
}

fn level_six_learned_all(hero_key: &str) -> Vec<dotaoss_client::ClientSession> {
    let h = hero(hero_key);
    let opp = if h == HeroId::AXE {
        HeroId::SVEN
    } else {
        HeroId::AXE
    };
    let (mut local, mut sessions) =
        support::local_with_modifiers(&[(Team::Radiant, h), (Team::Dire, opp)], Vec::new());
    local.world_mut().cheats = true;
    let lvls = crate::support::issue(
        &mut sessions[0],
        IssuedOrder::hero(Order::Cheat {
            cheat: Cheat::Levels { count: 5 },
        }),
    );
    support::step_accepted(&mut local, &mut sessions, &[&[lvls], &[]]);
    let n_abs = sessions[0]
        .own_hero()
        .expect("hero")
        .abilities
        .len()
        .min(10);
    for s in 0..n_abs {
        if let Ok(order) = support::try_issue(
            &mut sessions[0],
            IssuedOrder::hero(Order::Learn {
                slot: AbilitySlot(s as u8),
            }),
        ) {
            let streams = local.step(&[&[order], &[]]).expect("step learn");
            for (sess, st) in sessions.iter_mut().zip(streams) {
                support::fold(sess, st);
            }
        }
    }
    support::advance_sessions(&mut local, &mut sessions, 2);
    sessions
}

fn run_workshop_on_session(session: &dotaoss_client::ClientSession, hero_key: &str, body: &str) {
    let source = format!("function Think()\n  local bot = GetBot()\n  {body}\nend\n");
    let mut lua = workshop_team(Team::Radiant, SlotId(0), hero(hero_key), &source);
    let turn = lua.think(session).expect("workshop think");
    support::assert_ran_clean(&turn);
}

#[test]
fn r11_1_remaining_four_heroes_aoe_radius_match_dota_742a() {
    // Live Dota 7.42a (full 127/127 sweep A1):
    // dark_willow_bramble_maze == 500 (placement_range);
    // dark_willow_cursed_crown, dark_willow_bedlam, morphling_waveform,
    // templar_assassin_psi_blades, templar_assassin_psionic_trap,
    // tinker_march_of_the_machines == 0.
    let cases = [
        ("npc_dota_hero_dark_willow", "dark_willow_bramble_maze", 500),
        ("npc_dota_hero_dark_willow", "dark_willow_cursed_crown", 0),
        ("npc_dota_hero_dark_willow", "dark_willow_bedlam", 0),
        ("npc_dota_hero_morphling", "morphling_waveform", 0),
        (
            "npc_dota_hero_templar_assassin",
            "templar_assassin_psi_blades",
            0,
        ),
        (
            "npc_dota_hero_templar_assassin",
            "templar_assassin_psionic_trap",
            0,
        ),
        ("npc_dota_hero_tinker", "tinker_march_of_the_machines", 0),
    ];
    for (hero_key, ab_key, want) in cases {
        let sessions = level_six_learned_all(hero_key);
        let body = format!(
            r#"
            local ab = bot:GetAbilityByName("{ab_key}")
            assert(ab ~= nil and ab:GetLevel() == 1, "setup: {ab_key} lvl 1")
            assert(ab:GetAOERadius() == {want},
                "{ab_key} lvl1 GetAOERadius()=" .. ab:GetAOERadius() .. " want={want}")
            "#
        );
        run_workshop_on_session(&sessions[0], hero_key, &body);
    }
}

#[test]
fn r11_2_morphling_adaptive_strike_stun_duration_scales_with_str_agi_ratio() {
    // Live Dota 7.42a (full 127/127 sweep U1): level-6 Morphling (str=30, agi=54,
    // str/agi = 5/9) interpolates adaptive_strike stun between stun_min=0.5 and stun_max=1.4:
    // 0.5 + (30/54 - 0.5) * 0.9 = 0.550.
    let sessions = level_six_learned_all("npc_dota_hero_morphling");
    run_workshop_on_session(
        &sessions[0],
        "npc_dota_hero_morphling",
        r#"
        local s_all = bot:GetStunDuration(false)
        local s_avail = bot:GetStunDuration(true)
        assert(math.abs(s_all - 0.55) < 0.001, "morphling GetStunDuration(false)=" .. s_all)
        assert(math.abs(s_avail - 0.55) < 0.001, "morphling GetStunDuration(true)=" .. s_avail)
        "#,
    );
}
