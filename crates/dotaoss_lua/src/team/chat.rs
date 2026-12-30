use crate::engine::Value;
use dotaoss_proto::{Audience, Body, Heard, SlotId, Speaker};

use super::LuaTeam;
use crate::BindingError;

const MAX_CHAT_LINES: usize = 8;

pub(super) struct Input {
    slot: SlotId,
    text: String,
    team_only: bool,
}

pub(super) struct Inbox {
    dispatch: Value,
    inputs: Vec<Input>,
}

impl LuaTeam {
    /// Accepts bounded incoming chat from this team's filtered host stream.
    /// Enable before selection or play. Chat delivery is otherwise disabled.
    pub fn enable_chat_callbacks(&mut self) -> Result<(), BindingError> {
        if self.last_tick.is_some()
            || self.last_selection_tick.is_some()
            || self.incoming_chat.is_some()
        {
            return Err(BindingError::Configuration(
                "chat callbacks must be enabled once before execution",
            ));
        }
        self.lua.begin_tick();
        let dispatch = crate::api::chat::enable(&mut self.lua, self.state.clone())?;
        self.incoming_chat = Some(Inbox {
            dispatch,
            inputs: Vec::new(),
        });
        Ok(())
    }

    /// Queues a received seat text for the next Lua turn. Excess, invalid and
    /// unsupported chat is ignored. The callback receives the engine player ID.
    pub fn queue_chat(&mut self, heard: &Heard) -> bool {
        let Some(inbox) = &mut self.incoming_chat else {
            return false;
        };
        let (Speaker::Seat(slot), Body::Text(text)) = (&heard.from, &heard.line.body) else {
            return false;
        };
        if slot.index() >= 10
            || heard.line.to == Audience::Spectators
            || inbox.inputs.len() >= MAX_CHAT_LINES
            || text.len() > dotaoss_proto::MAX_CHAT_BYTES
            || dotaoss_core::chat_text_fault(text).is_some()
        {
            return false;
        }
        inbox.inputs.push(Input {
            slot: *slot,
            text: text.clone(),
            team_only: heard.line.to == Audience::Team,
        });
        true
    }

    pub(super) fn take_chat(&mut self) -> Vec<Input> {
        self.incoming_chat
            .as_mut()
            .map_or_else(Vec::new, |inbox| std::mem::take(&mut inbox.inputs))
    }

    pub(super) fn deliver_chat(&mut self, messages: &[Input]) -> Vec<super::CallbackFailure> {
        let Some(dispatch) = self.incoming_chat.as_ref().map(|inbox| inbox.dispatch) else {
            return Vec::new();
        };
        let mut errors = Vec::new();
        for line in messages {
            self.active_script.clear();
            self.active_script.push_str("chat_callback");
            self.active_phase = "ChatCallback";
            let result = self.lua.string(line.text.as_bytes()).and_then(|text| {
                self.call_script(
                    dispatch,
                    &[
                        Value::Number(f64::from(line.slot.index())),
                        text,
                        Value::Boolean(line.team_only),
                    ],
                )
            });
            let seat = self.state.borrow().active_bot_index();
            if let Some(seat) = seat {
                self.state.borrow_mut().flush_actions(seat, false);
            }
            if let Err(error) = result {
                errors.push(self.capture_callback_failure(error));
            }
        }
        errors
    }
}
