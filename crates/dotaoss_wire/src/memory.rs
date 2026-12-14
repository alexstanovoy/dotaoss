//! A caller-driven byte link to a host, without an OS socket or worker.
//! A fresh pair has a fresh decoder and compression window in each direction.
use std::io;
use std::time::Instant;

use dotaoss_proto::{PlayerId, ServerMsg};

use crate::client::Stream;
use crate::server::{Conn, Connection, Terms};

pub struct Link {
    pub server: Conn,
    client: Stream,
}

impl Link {
    pub fn pair(id: PlayerId, terms: &Terms<'_>, now: Instant) -> io::Result<(Connection, Self)> {
        let (connection, server) = Connection::in_memory(id, terms, now)?;
        Ok((
            connection,
            Self {
                server,
                client: Stream::new(terms.build_id),
            },
        ))
    }

    /// Receive at most one decoded message. Partial writes leave the
    /// remaining bytes in the same frame until the next call.
    pub fn recv(&mut self, now: Instant) -> io::Result<Option<ServerMsg>> {
        if let Some(message) = self.client.next(&mut &[][..])? {
            return Ok(Some(message));
        }
        while let Some(mut bytes) = self.server.poll_transmit(now)? {
            let offered = bytes.len();
            let message = self.client.next(&mut bytes)?;
            let taken = offered - bytes.len();
            self.server.written(taken)?;
            if message.is_some() {
                return Ok(message);
            }
        }
        Ok(None)
    }
}
