//! Client UI [`App`] test bridge on [`TestServer`].

use std::cell::RefCell;
use std::rc::Rc;

use dotaoss_client::ui::App;
use dotaoss_client::{LiveLink, Source};
use dotaoss_proto::{ClientMsg, ServerMsg, SlotId};

use crate::{SeatHandle, TestServer};

/// Minimal in-memory [`LiveLink`] capturing outbound [`ClientMsg`] frames from [`App`].
pub struct CapturingLiveLink {
    sent: Rc<RefCell<Vec<ClientMsg>>>,
}

impl LiveLink for CapturingLiveLink {
    fn poll(&mut self) -> Vec<ServerMsg> {
        Vec::new()
    }

    fn send(&mut self, msg: &ClientMsg) -> std::io::Result<()> {
        self.sent.borrow_mut().push(msg.clone());
        Ok(())
    }

    fn is_closed(&self) -> bool {
        false
    }
}

impl TestServer {
    /// Constructs a live [`App`] primed with this match's real [`ServerMsg::MatchStart`] and
    /// `seat`'s current [`ServerMsg::Snapshot`], returning `(app, captured_client_msgs)`.
    #[track_caller]
    pub fn ui_app(&self, seat: SeatHandle) -> (App, Rc<RefCell<Vec<ClientMsg>>>) {
        let sent = Rc::new(RefCell::new(Vec::new()));
        let mut app = App::new(Source::Live(Box::new(CapturingLiveLink {
            sent: Rc::clone(&sent),
        })));
        app.my_slot = Some(SlotId(seat.seat));
        app.handle(self.match_start_msg());
        self.push_snapshot_to_app(seat, &mut app);
        (app, sent)
    }

    /// Feeds `seat`'s current wire [`dotaoss_proto::WorldView`] snapshot into `app`.
    #[track_caller]
    pub fn push_snapshot_to_app(&self, seat: SeatHandle, app: &mut App) {
        app.handle(ServerMsg::Snapshot {
            view: self.raw_view(seat.index()).clone(),
        });
    }
}
