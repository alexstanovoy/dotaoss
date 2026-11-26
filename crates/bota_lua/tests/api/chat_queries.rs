use crate::support;
use bota_lua::{Keys, Limits, LuaTeam, ModuleBank, ScriptKind};
use bota_proto::{Audience, Body, HeroId, SlotId, Team};
fn chat_team() -> LuaTeam {
    support::seat_team(
        Team::Radiant,
        SlotId(0),
        HeroId::SHADOW_FIEND,
        Limits::DEFAULT,
        Keys {
            hash: [1, 2],
            random: 3,
        },
    )
}

fn host(source: &str) -> LuaTeam {
    let mut lua = chat_team();
    lua.add_script(SlotId(0), ScriptKind::Takeover, "chat", source.as_bytes())
        .unwrap();
    lua
}
fn rate(name: &str) {
    let (mut local, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let mut lua = host(&format!(
        "function Think() GetBot():{name}(' hello ',true); GetBot():{name}('second',false) end"
    ));
    for turn in 0..31 {
        let result = lua.think(&sessions[0]).unwrap();
        assert!(result.failures.is_empty(), "{:?}", result.failures);
        assert_eq!(
            result.bots[0].chat.len(),
            usize::from(turn == 0 || turn == 30)
        );
        if let Some(line) = result.bots[0].chat.first() {
            assert_eq!(line.to, Audience::All);
            assert_eq!(line.body, Body::Text("hello".to_owned()));
        }
        for (session, stream) in sessions.iter_mut().zip(local.step(&[&[], &[]]).unwrap()) {
            support::fold(session, stream);
        }
    }
}
#[test]
fn immediate_chat_is_bounded_and_rate_limited_on_simulation_ticks() {
    rate("ActionImmediate_Chat");
}
#[test]
fn chat_alias_has_the_same_bounded_rate_contract() {
    rate("Action_Chat");
}
#[test]
fn hostile_text_is_rejected_and_a_callback_error_keeps_the_consumed_chat_slot() {
    let (mut local, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let mut lua = host(
        r#"local failed=false
 function Think()
  local b=GetBot()
  for _,text in ipairs({'\255','\27[31m','\nforged',string.rep('x',513)}) do assert(not pcall(b.ActionImmediate_Chat,b,text,false)) end
  b:ActionImmediate_Chat('safe',false)
  if not failed then failed=true;error('discard this turn') end
 end"#,
    );
    let result = lua.think(&sessions[0]).unwrap();
    assert_eq!(result.failures.len(), 1);
    assert_eq!(result.bots[0].chat.len(), 1);
    for (session, stream) in sessions.iter_mut().zip(local.step(&[&[], &[]]).unwrap()) {
        support::fold(session, stream);
    }
    let result = lua.think(&sessions[0]).unwrap();
    assert!(result.failures.is_empty(), "{:?}", result.failures);
    assert!(
        result.bots[0].chat.is_empty(),
        "the committed line still consumes its rate slot"
    );
    for _ in 0..29 {
        for (session, stream) in sessions.iter_mut().zip(local.step(&[&[], &[]]).unwrap()) {
            support::fold(session, stream);
        }
    }
    let result = lua.think(&sessions[0]).unwrap();
    assert!(result.failures.is_empty());
    assert_eq!(result.bots[0].chat.len(), 1);
    assert_eq!(result.bots[0].chat[0].to, Audience::Team);
}

#[test]
fn immediate_ping_reaches_the_local_team_through_the_normal_chat_stream() {
    let mut lua = host(PING_SCRIPT);
    assert_team_ping(&mut lua);
}

const PING_SCRIPT: &str = "function Think() GetBot():ActionImmediate_Ping(17, 153, false) end";

#[test]
fn workshop_immediate_ping_reaches_the_local_team_through_the_normal_chat_stream() {
    let mut lua = chat_team();
    let mut modules = ModuleBank::new(Limits::DEFAULT);
    modules.prepare_workshop();
    modules
        .insert("bots/bot_generic", PING_SCRIPT.as_bytes())
        .unwrap();
    lua.set_modules(modules).unwrap();
    lua.load_pack().unwrap();
    assert_team_ping(&mut lua);
}

fn assert_team_ping(lua: &mut LuaTeam) {
    use bota_proto::{Ping, PingAt, PingKind, ServerMsg, Vec2};
    let (mut local, sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let result = lua.think(&sessions[0]).unwrap();
    assert!(result.failures.is_empty(), "{:?}", result.failures);
    let step = local
        .step_with_lines(&[&[], &[]], &[&result.bots[0].chat, &[]])
        .unwrap();
    let expected = Body::Ping(Ping {
        kind: PingKind::Danger,
        at: PingAt::Spot(Vec2::from_ints(9216, 9344)),
    });
    assert!(step.streams[0].iter().any(|message| matches!(
        message, ServerMsg::Heard(heard) if heard.line.body == expected
    )));
    assert!(
        !step.streams[1]
            .iter()
            .any(|message| matches!(message, ServerMsg::Heard(_)))
    );
}
