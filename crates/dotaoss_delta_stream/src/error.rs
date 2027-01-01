use std::fmt;
use std::io;

/// Why bytes were refused, or a state could not be written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[must_use]
pub enum StreamError {
    /// The bytes end inside a field.
    Truncated,
    /// Bytes follow where the input should end.
    Trailing,
    /// A number is not in its shortest form.
    Overlong,
    /// A number is not one that its field may hold.
    OutOfRange,
    /// A bit that means nothing is set.
    Reserved,
    /// No frame that travels this way has this tag.
    UnknownTag(u8),
    /// What is named would pass its limit.
    TooLarge(&'static str),
    /// The body is packed, and this build has no `log` feature to unpack it.
    Packed,
    /// The Zstandard frame of a body or a chunk is broken.
    Unpacking,
    /// The magic bytes of a log or of one of its parts are not there.
    Magic,
    /// A log of a version that this build does not read.
    Version(u8),
    /// Steps that do not follow each other, or one without a state to start from.
    Gap,
    /// A state is not the one that was sent.
    WrongHash,
    /// Two states in a row differ from those that were sent: the codecs of the two ends are not the same, and asking again cannot
    /// help.
    CodecsDiffer,
    /// The codec refuses a state or a step, and says why.
    Codec(&'static str),
    /// A tick before the last one.
    TickWentBack {
        last: u32,
        next: u32,
    },
    /// A stream has used up its sequence numbers.
    Exhausted,
    /// An earlier failure left the log without its output.
    Closed,
    Io(io::ErrorKind),
}

impl fmt::Display for StreamError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Truncated => f.write_str("the bytes end inside a field"),
            Self::Trailing => f.write_str("bytes follow the end"),
            Self::Overlong => f.write_str("a number is not in its shortest form"),
            Self::OutOfRange => f.write_str("a number is out of its range"),
            Self::Reserved => f.write_str("a reserved bit is set"),
            Self::UnknownTag(tag) => write!(f, "no frame here has tag {tag}"),
            Self::TooLarge(what) => write!(f, "{what} is over its limit"),
            Self::Packed => f.write_str("a packed body needs the `log` feature"),
            Self::Unpacking => f.write_str("a Zstandard frame is broken"),
            Self::Magic => f.write_str("the magic bytes are missing"),
            Self::Version(version) => write!(f, "log version {version} is not supported"),
            Self::Gap => f.write_str("a step does not follow the state before it"),
            Self::WrongHash => f.write_str("a state is not the one that was sent"),
            Self::CodecsDiffer => f.write_str("the codecs of the two ends differ"),
            Self::Codec(why) => write!(f, "the codec refuses: {why}"),
            Self::TickWentBack { last, next } => write!(f, "tick {next} comes after tick {last}"),
            Self::Exhausted => f.write_str("the stream has no sequence numbers left"),
            Self::Closed => f.write_str("the log was closed by an earlier failure"),
            Self::Io(kind) => write!(f, "input or output failed: {kind}"),
        }
    }
}

impl std::error::Error for StreamError {}

impl From<io::Error> for StreamError {
    fn from(error: io::Error) -> Self {
        Self::Io(error.kind())
    }
}
