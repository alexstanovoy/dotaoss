//! The control connection, with DotaOSS's fingerprint, the folded view and the
//! automatic answers.

use radovid_client::proto::{
    AccountInfo, AccountKind, Audience, ClientInfo, ClientMsg, Error, Event, Limits, MatchId,
    ProposalId, QueueEntryId, Reply, RulesetId, RulesetInfo, Secret, SessionToken,
    valid_nickname_prefix,
};
use radovid_client::{ClientError, Incoming};

use crate::game::{GAME, fingerprint};
use crate::search::Searches;
use crate::tls::Tls;

#[cfg(all(feature = "web", target_arch = "wasm32"))]
type Backend = radovid_client::WebClient;
#[cfg(not(all(feature = "web", target_arch = "wasm32")))]
type Backend = radovid_client::Background;

#[cfg(not(target_arch = "wasm32"))]
fn subscribe(
    backend: &mut Backend,
    forward: Option<std::task::Waker>,
) -> std::sync::mpsc::Receiver<()> {
    use std::sync::{Arc, mpsc};
    use std::task::{Wake, Waker};

    struct Ready(mpsc::SyncSender<()>, Option<Waker>);
    impl Wake for Ready {
        fn wake(self: Arc<Self>) {
            // One pending wake covers the entire queue. Registration also wakes once,
            // closing the gap between the last empty poll and installing the waker.
            #[expect(
                clippy::let_underscore_must_use,
                reason = "capacity-1 wake channel: Full means a wake is already pending, Disconnected means waiter dropped"
            )]
            let _ = self.0.try_send(());
            if let Some(waker) = &self.1 {
                waker.wake_by_ref();
            }
        }
    }

    let (sender, receiver) = mpsc::sync_channel(1);
    backend.set_waker(Arc::new(Ready(sender, forward)).into());
    receiver
}

/// Requests whose answers the client files; more unanswered ones than this
/// mean the service is not answering.
const MAX_FILED: usize = 1024;

/// What the answer to a request is filed under.
enum Kind {
    Limits(Option<RulesetId>),
    Accept(ProposalId),
    /// Nothing is filed; the answer only tells whether it worked.
    Plain,
}

struct Filed {
    seq: u32,
    kind: Kind,
    /// The client asked for its own sake: the answer is not handed on.
    own: bool,
}

/// The control connection of a DotaOSS client. Nothing blocks except
/// [`Client::wait`]; everything the service says comes out of
/// [`Client::poll`], after the client has noted it in its view.
pub struct Client {
    /// The link; none once [`Client::hang_up`] closed it.
    backend: Option<Backend>,
    #[cfg(not(target_arch = "wasm32"))]
    activity: std::sync::mpsc::Receiver<()>,
    /// What the service said about itself and the account, kept past a hang-up.
    kept: Option<(Vec<RulesetInfo>, Option<AccountInfo>)>,
    searches: Searches,
    limits: Vec<(Option<RulesetId>, Limits)>,
    filed: Vec<Filed>,
    session: Option<SessionToken>,
    auto_accept: Option<bool>,
}

impl Client {
    /// Forward control connection notifications to an embedding caller.
    pub fn set_waker(&mut self, waker: std::task::Waker) {
        if let Some(backend) = &mut self.backend {
            #[cfg(target_arch = "wasm32")]
            backend.set_waker(waker);
            #[cfg(not(target_arch = "wasm32"))]
            {
                self.activity = subscribe(backend, Some(waker));
            }
        }
    }

    /// Starts connecting to `url` (`wss://host:port`, with or without
    /// `/control`) and queues the Hello that names DotaOSS's wire fingerprint.
    /// The Welcome arrives as the reply to sequence number 1.
    #[cfg(not(all(feature = "web", target_arch = "wasm32")))]
    pub fn open(url: &str, tls: &Tls) -> Result<Client, ClientError> {
        Ok(Self::with(Backend::open(url, &tls.control, fingerprint())?))
    }

    /// As on the desktop, over the browser's WebSocket, which brings its own
    /// trust.
    #[cfg(all(feature = "web", target_arch = "wasm32"))]
    pub fn open(url: &str, _tls: &Tls) -> Result<Client, ClientError> {
        Ok(Self::with(Backend::open(url, fingerprint())?))
    }

    fn with(backend: Backend) -> Client {
        #[cfg(not(target_arch = "wasm32"))]
        let mut backend = backend;
        Client {
            #[cfg(not(target_arch = "wasm32"))]
            activity: subscribe(&mut backend, None),
            backend: Some(backend),
            kept: None,
            searches: Searches::default(),
            limits: Vec::new(),
            filed: Vec::new(),
            session: None,
            auto_accept: None,
        }
    }

    /// Sends a request; its answer comes out of [`Client::poll`] as a reply
    /// with the sequence number returned. Lobbies, ladders and the rest of the
    /// protocol go through here.
    pub fn request(&mut self, msg: ClientMsg) -> Result<u32, ClientError> {
        self.send(msg, false)
    }

    fn send(&mut self, msg: ClientMsg, own: bool) -> Result<u32, ClientError> {
        let kind = match &msg {
            ClientMsg::Limits { ruleset } => Kind::Limits(ruleset.clone()),
            ClientMsg::MatchAccept { proposal } => Kind::Accept(*proposal),
            _ => Kind::Plain,
        };
        let filing = own || !matches!(kind, Kind::Plain);
        if filing && self.filed.len() >= MAX_FILED {
            return Err(ClientError::Protocol(
                "too many unanswered requests".to_owned(),
            ));
        }
        let seq = self
            .backend
            .as_mut()
            .ok_or(ClientError::Closed)?
            .request(msg)?;
        if filing {
            self.filed.push(Filed { seq, kind, own });
        }
        Ok(seq)
    }

    pub fn register(
        &mut self,
        login: &str,
        password: &str,
        kind: AccountKind,
        version: Option<String>,
    ) -> Result<u32, ClientError> {
        self.request(ClientMsg::Register {
            login: login.to_owned(),
            password: Secret::new(password),
            kind,
            client: ClientInfo {
                retired_bot_version: None,
                version,
            },
        })
    }

    pub fn login(
        &mut self,
        login: &str,
        password: &str,
        version: Option<String>,
    ) -> Result<u32, ClientError> {
        self.request(ClientMsg::Login {
            login: login.to_owned(),
            password: Secret::new(password),
            client: ClientInfo {
                retired_bot_version: None,
                version,
            },
        })
    }

    /// Logs in again with the token of an earlier login.
    pub fn resume(
        &mut self,
        session: SessionToken,
        version: Option<String>,
    ) -> Result<u32, ClientError> {
        self.request(ClientMsg::Resume {
            session,
            client: ClientInfo {
                retired_bot_version: None,
                version,
            },
        })
    }

    /// Adds a queue entry for `ruleset`; the entry shows up in
    /// [`Client::searches`] with the reply.
    pub fn queue(&mut self, ruleset: &RulesetId) -> Result<u32, ClientError> {
        self.request(ClientMsg::QueueJoin {
            ruleset: ruleset.clone(),
        })
    }

    /// Starts one search in humans, everyone, or both queues. Bots may use
    /// everyone only. Leaving either entry cancels this whole search.
    pub fn queue_with_audiences(
        &mut self,
        ruleset: &RulesetId,
        audiences: &[Audience],
    ) -> Result<u32, ClientError> {
        self.request(ClientMsg::QueueJoinAudiences {
            ruleset: ruleset.clone(),
            audiences: audiences.to_vec(),
        })
    }

    pub fn leave_queue(&mut self, entry: QueueEntryId) -> Result<u32, ClientError> {
        self.request(ClientMsg::QueueLeave { entry })
    }

    pub fn accept(&mut self, proposal: ProposalId) -> Result<u32, ClientError> {
        self.request(ClientMsg::MatchAccept { proposal })
    }

    /// Declines `proposal`: the entry leaves the queue and the account waits
    /// out the decline cooldown. The others go back to their places.
    pub fn decline(&mut self, proposal: ProposalId) -> Result<u32, ClientError> {
        self.request(ClientMsg::MatchDecline { proposal })
    }

    /// Asks for the handoff of a match of the account that has not finished:
    /// to take the seat again after a break, or to watch from another device.
    pub fn handoff(&mut self, match_id: MatchId) -> Result<u32, ClientError> {
        self.request(ClientMsg::MatchHandoff { match_id })
    }

    /// Asks for the limits as they apply to the account, in general or for
    /// one ruleset. The client already asked for the general ones on
    /// connecting and on logging in; [`Client::limits`] has the answers.
    pub fn request_limits(&mut self, ruleset: Option<RulesetId>) -> Result<u32, ClientError> {
        self.request(ClientMsg::Limits { ruleset })
    }

    /// A mode's configured top-N Humans/Bots board, literal nickname-prefix search,
    /// and this account's own position. The reply is LeaderboardPage.
    pub fn leaderboard(
        &mut self,
        ruleset: &RulesetId,
        kind: AccountKind,
        prefix: &str,
    ) -> Result<u32, ClientError> {
        if !valid_nickname_prefix(prefix) {
            return Err(ClientError::Refused(Error::BadLeaderboardSearch));
        }
        self.request(ClientMsg::Leaderboard {
            ruleset: ruleset.clone(),
            kind,
            prefix: prefix.to_owned(),
        })
    }

    /// Fetches the public image separately from profile/leaderboard cache versions.
    pub fn get_avatar(
        &mut self,
        account: radovid_client::proto::AccountId,
    ) -> Result<u32, ClientError> {
        self.request(ClientMsg::GetAvatar { account })
    }

    /// Fetches changed images for up to 100 distinct accounts using one lookup token. The reply
    /// covers the first `answered` queries (images arrive in replies of a bounded size): ask
    /// again about the rest.
    pub fn get_avatars(
        &mut self,
        accounts: &[radovid_client::proto::AvatarQuery],
    ) -> Result<u32, ClientError> {
        if !radovid_client::proto::valid_avatar_batch(accounts) {
            return Err(ClientError::Refused(Error::BadAvatarBatch));
        }
        self.request(ClientMsg::GetAvatars {
            accounts: accounts.to_vec(),
        })
    }

    /// Uploads an avatar: a static 256x256 PNG of at most `MAX_AVATAR_BYTES`, as
    /// `proto::encode_avatar_rgba` makes one from any picture. Full validation belongs to the
    /// service.
    pub fn set_avatar(&mut self, png: &[u8]) -> Result<u32, ClientError> {
        if png.len() > radovid_client::proto::MAX_AVATAR_BYTES {
            return Err(ClientError::Refused(Error::BadAvatar));
        }
        self.request(ClientMsg::SetAvatar { png: png.to_vec() })
    }

    /// Removal shares the persisted per-account upload quota.
    pub fn remove_avatar(&mut self) -> Result<u32, ClientError> {
        self.request(ClientMsg::RemoveAvatar)
    }

    /// The next message from the service, if any. The client has noted it
    /// before it comes out: the view and the limits are already up to date,
    /// and a proposal has already been accepted if that is automatic.
    pub fn poll(&mut self) -> Result<Option<Incoming>, ClientError> {
        while let Some(incoming) = match self.backend.as_mut() {
            Some(backend) => backend.poll()?,
            None => None,
        } {
            if let Some(shown) = self.note(incoming)? {
                return Ok(Some(shown));
            }
        }
        Ok(None)
    }

    /// As [`Client::poll`], waiting up to `timeout` for a message. Not for
    /// the browser, where nothing may block.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn wait(&mut self, timeout: std::time::Duration) -> Result<Option<Incoming>, ClientError> {
        let started = std::time::Instant::now();
        loop {
            let next = self.poll()?;
            if next.is_some() || self.hung_up() {
                return Ok(next);
            }
            let remaining = timeout.saturating_sub(started.elapsed());
            if remaining.is_zero() || self.activity.recv_timeout(remaining).is_err() {
                return self.poll();
            }
        }
    }

    fn note(&mut self, incoming: Incoming) -> Result<Option<Incoming>, ClientError> {
        match &incoming {
            Incoming::Reply { seq, result } => {
                let filed = self
                    .filed
                    .iter()
                    .position(|f| f.seq == *seq)
                    .map(|at| self.filed.swap_remove(at));
                if let Ok(reply) = result {
                    self.note_reply(reply, filed.as_ref().map(|f| &f.kind))?;
                }
                if filed.is_some_and(|f| f.own) {
                    return Ok(None);
                }
            }
            Incoming::Event(event) => self.note_event(event)?,
        }
        Ok(Some(incoming))
    }

    fn note_reply(&mut self, reply: &Reply, filed: Option<&Kind>) -> Result<(), ClientError> {
        self.searches.fold_reply(reply);
        match reply {
            Reply::Welcome { .. } => {
                self.send(ClientMsg::Limits { ruleset: None }, true)?;
            }
            Reply::LoggedIn {
                session,
                activities,
                ..
            } => {
                self.switch_session(*session);
                self.searches.start(activities);
                self.send(ClientMsg::Rulesets, true)?;
                self.send(ClientMsg::Limits { ruleset: None }, true)?;
            }
            Reply::Limits { limits } => {
                if let Some(Kind::Limits(ruleset)) = filed {
                    match self.limits.iter_mut().find(|(r, _)| r == ruleset) {
                        Some(known) => known.1 = *limits,
                        None => self.limits.push((ruleset.clone(), *limits)),
                    }
                }
            }
            Reply::Done => {
                if let Some(Kind::Accept(proposal)) = filed {
                    self.searches.answered(*proposal);
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn note_event(&mut self, event: &Event) -> Result<(), ClientError> {
        self.searches.fold_event(event);
        if let Event::MatchProposed { proposal } = event
            && self.auto_accepting()
        {
            self.send(
                ClientMsg::MatchAccept {
                    proposal: proposal.proposal,
                },
                true,
            )?;
        }
        Ok(())
    }

    fn auto_accepting(&self) -> bool {
        self.auto_accept
            .unwrap_or_else(|| self.me().is_some_and(|me| me.kind == AccountKind::Bot))
    }

    /// Whether proposals are accepted at once: on for a bot account unless
    /// told otherwise, off for a human one (a menu shows the prompt).
    pub fn auto_accept(&self) -> bool {
        self.auto_accepting()
    }

    pub fn set_auto_accept(&mut self, on: bool) {
        self.auto_accept = Some(on);
    }

    /// The searches in flight, as the service last told them.
    pub fn searches(&self) -> &Searches {
        &self.searches
    }

    /// The limits that apply to the account, in general (`None`) or for a
    /// ruleset, once the service has told them. Per-account concurrency
    /// (`games_per_account`), the accept timeout, the decline cooldown and the
    /// capacities.
    pub fn limits(&self, ruleset: Option<&RulesetId>) -> Option<Limits> {
        self.limits
            .iter()
            .find(|(r, _)| r.as_ref() == ruleset)
            .map(|(_, limits)| *limits)
    }

    /// The rulesets this build can play: those of DotaOSS's game and wire.
    pub fn rulesets(&self) -> impl Iterator<Item = &RulesetInfo> {
        let known = match (&self.backend, &self.kept) {
            (Some(backend), _) => backend.control().rulesets(),
            (None, Some((rulesets, _))) => rulesets,
            (None, None) => &[],
        };
        known
            .iter()
            .filter(|r| r.game == GAME && dotaoss_core::admits_wire(r.game_fingerprint))
    }

    /// The account, once logged in.
    pub fn me(&self) -> Option<&AccountInfo> {
        match (&self.backend, &self.kept) {
            (Some(backend), _) => backend.control().me(),
            (None, Some((_, me))) => me.as_ref(),
            (None, None) => None,
        }
    }

    /// Closes the link and keeps the view: the searches, limits, rulesets and account stay
    /// readable (the searches in flight are not: nothing tells them any more), requests fail with [`ClientError::Closed`] and nothing more is received. For a
    /// client that has nothing live to hear and would only hold a socket idle.
    pub fn hang_up(&mut self) {
        if let Some(backend) = self.backend.take() {
            let control = backend.control();
            self.kept = Some((control.rulesets().to_vec(), control.me().cloned()));
            self.searches.forget_live();
        }
    }

    /// Whether [`Client::hang_up`] closed the link.
    pub fn hung_up(&self) -> bool {
        self.backend.is_none()
    }

    /// A login of another session is another account's: its searches and limits start over.
    fn switch_session(&mut self, session: SessionToken) {
        if self.session.is_some_and(|known| known != session) {
            self.searches = Searches::default();
            self.limits.clear();
        }
        self.session = Some(session);
    }

    /// The token of the last login, to [`Client::resume`] with.
    pub fn session(&self) -> Option<SessionToken> {
        self.session
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use radovid_client::proto::{AccountGameLimit, RatingWindow};

    fn limits() -> Limits {
        let window = RatingWindow {
            initial: 100,
            widen_per_minute: 10,
            maximum: 400,
        };
        Limits {
            retired_games_per_account: 0,
            accept_timeout_ms: 30_000,
            decline_cooldown_ms: 60_000,
            queue_capacity: 100,
            game_capacity: 10,
            lobby_games_max: 5,
            games_per_source: 4,
            games_per_account: AccountGameLimit::Limited(2),
            custom_match_capacity: 5,
            games_per_ipv6_48: 8,
            ranked_window: window,
            unranked_window: window,
            leaderboard_size: 100,
        }
    }

    fn offline() -> Client {
        Client {
            backend: None,
            #[cfg(not(target_arch = "wasm32"))]
            activity: std::sync::mpsc::sync_channel(1).1,
            kept: None,
            searches: Searches::default(),
            limits: vec![(None, limits())],
            filed: Vec::new(),
            session: None,
            auto_accept: None,
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_hung_up_client_returns_without_waiting_even_for_an_unbounded_deadline() {
        let mut client = offline();
        assert!(client.wait(std::time::Duration::MAX).unwrap().is_none());
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn waiting_with_an_embedding_waker_reports_the_background_error() {
        use std::sync::{Arc, mpsc};
        use std::task::Wake;
        use std::time::Duration;

        struct Notify(mpsc::Sender<()>);
        impl Wake for Notify {
            fn wake(self: Arc<Self>) {
                #[expect(
                    clippy::let_underscore_must_use,
                    reason = "test waker receiver may drop after asserting readiness"
                )]
                let _ = self.0.send(());
            }
        }

        // The background worker rejects the scheme locally, without a network connection.
        let mut client = Client::open("invalid://example", &Tls::webpki()).unwrap();
        let (sender, receiver) = mpsc::channel();
        client.set_waker(Arc::new(Notify(sender)).into());
        receiver
            .try_recv()
            .expect("the embedding caller is woken on registration");
        assert!(matches!(
            client.wait(Duration::from_secs(5)),
            Err(ClientError::BadUrl(_))
        ));
    }

    /// The limits a service told one account never stand for the next one logged in on the same
    /// client; a resumed session keeps them.
    #[test]
    fn a_login_of_another_session_forgets_the_previous_accounts_limits() {
        let mut client = offline();
        client.switch_session(SessionToken([1; 32]));
        assert_eq!(client.limits(None), Some(limits()), "the first login");
        client.switch_session(SessionToken([1; 32]));
        assert_eq!(
            client.limits(None),
            Some(limits()),
            "the same session resumed"
        );
        client.switch_session(SessionToken([2; 32]));
        assert_eq!(client.limits(None), None, "another account");
        assert_eq!(client.session(), Some(SessionToken([2; 32])));
    }
}
