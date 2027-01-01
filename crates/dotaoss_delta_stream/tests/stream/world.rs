//! A small world for the tests and the fuzz targets, and a codec that foretells where its bodies walk.

use dotaoss_delta_stream::varint::{Reader, write_u32, write_u64};
use dotaoss_delta_stream::{Codec, Delta, Step, StreamError};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct World {
    pub tick: u32,
    pub bodies: Vec<Body>,
    /// Runs down in a pause, while the tick stands still.
    pub countdown: u32,
    /// What happened on this tick.
    pub events: Vec<u32>,
    pub blob: Vec<u8>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Body {
    pub x: i32,
    pub y: i32,
    pub health: i32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct WorldCodec;

const MAX_BODIES: usize = 4_096;

fn write_signed(out: &mut Vec<u8>, value: i32) {
    write_u32(out, (value << 1 ^ value >> 31).cast_unsigned());
}

fn read_signed(reader: &mut Reader<'_>) -> Result<i32, StreamError> {
    let value = reader.u32()?;
    Ok((value >> 1).cast_signed() ^ -(value & 1).cast_signed())
}

/// Where a body is foretold to be: on, as it went in the step before.
fn foretell(older: Option<&World>, previous: &World, at: usize, step: Step) -> Body {
    let last = previous.bodies.get(at).copied().unwrap_or_default();
    let before = older
        .filter(|_| step.before > 0)
        .and_then(|older| older.bodies.get(at));
    let Some(before) = before else {
        return last;
    };
    let on = |last: i32, before: i32| {
        let way = i64::from(last.wrapping_sub(before)) * i64::from(step.ticks);
        last.wrapping_add((way / i64::from(step.before)) as i32)
    };
    Body {
        x: on(last.x, before.x),
        y: on(last.y, before.y),
        health: last.health,
    }
}

fn write_rest(world: &World, out: &mut Vec<u8>) {
    write_u32(out, world.countdown);
    write_u64(out, world.events.len() as u64);
    for event in &world.events {
        write_u32(out, *event);
    }
}

fn read_rest(reader: &mut Reader<'_>, world: &mut World) -> Result<(), StreamError> {
    world.countdown = reader.u32()?;
    for _ in 0..reader.length(256, "the events")? {
        world.events.push(reader.u32()?);
    }
    Ok(())
}

impl Codec for WorldCodec {
    type State = World;
    const TWO_STEP: bool = true;

    fn encode_snapshot(&self, state: &World, out: &mut Vec<u8>) -> Result<(), StreamError> {
        write_u32(out, state.tick);
        write_u64(out, state.bodies.len() as u64);
        for body in &state.bodies {
            for value in [body.x, body.y, body.health] {
                write_signed(out, value);
            }
        }
        write_rest(state, out);
        out.extend_from_slice(&state.blob);
        Ok(())
    }

    fn decode_snapshot(&self, bytes: &[u8]) -> Result<World, StreamError> {
        let mut reader = Reader::new(bytes);
        let mut world = World {
            tick: reader.u32()?,
            ..World::default()
        };
        for _ in 0..reader.length(MAX_BODIES, "the bodies")? {
            world.bodies.push(Body {
                x: read_signed(&mut reader)?,
                y: read_signed(&mut reader)?,
                health: read_signed(&mut reader)?,
            });
        }
        read_rest(&mut reader, &mut world)?;
        world.blob = reader.rest().to_vec();
        Ok(world)
    }

    fn encode_delta(
        &self,
        older: Option<&World>,
        previous: &World,
        next: &World,
        step: Step,
        out: &mut Vec<u8>,
    ) -> Result<Delta, StreamError> {
        if *next == self.advance(previous, step.ticks) {
            return Ok(Delta::Unchanged);
        }
        write_u64(out, next.bodies.len() as u64);
        let mut skipped = 0u32;
        for (at, body) in next.bodies.iter().enumerate() {
            let guess = foretell(older, previous, at, step);
            if *body == guess {
                skipped += 1;
                continue;
            }
            write_u32(out, skipped);
            skipped = 0;
            write_signed(out, body.x.wrapping_sub(guess.x));
            write_signed(out, body.y.wrapping_sub(guess.y));
            write_signed(out, body.health.wrapping_sub(guess.health));
        }
        write_u32(out, skipped);
        write_rest(next, out);
        if next.blob != previous.blob {
            out.push(1);
            out.extend_from_slice(&next.blob);
        }
        Ok(Delta::Changed)
    }

    fn decode_delta(
        &self,
        older: Option<&World>,
        previous: &World,
        step: Step,
        bytes: &[u8],
    ) -> Result<World, StreamError> {
        let mut reader = Reader::new(bytes);
        let count = reader.length(MAX_BODIES, "the bodies")?;
        let mut world = World {
            tick: previous.tick.saturating_add(step.ticks),
            ..World::default()
        };
        while world.bodies.len() <= count {
            let skipped = reader.length(count - world.bodies.len(), "the bodies")?;
            for _ in 0..skipped {
                let at = world.bodies.len();
                world.bodies.push(foretell(older, previous, at, step));
            }
            if world.bodies.len() == count {
                break;
            }
            let guess = foretell(older, previous, world.bodies.len(), step);
            world.bodies.push(Body {
                x: guess.x.wrapping_add(read_signed(&mut reader)?),
                y: guess.y.wrapping_add(read_signed(&mut reader)?),
                health: guess.health.wrapping_add(read_signed(&mut reader)?),
            });
        }
        read_rest(&mut reader, &mut world)?;
        world.blob = match reader.left() {
            0 => previous.blob.clone(),
            _ if reader.byte()? == 1 => reader.rest().to_vec(),
            _ => return Err(StreamError::Reserved),
        };
        Ok(world)
    }

    fn advance(&self, state: &World, ticks: u32) -> World {
        World {
            tick: state.tick.saturating_add(ticks),
            events: Vec::new(),
            ..state.clone()
        }
    }
}
