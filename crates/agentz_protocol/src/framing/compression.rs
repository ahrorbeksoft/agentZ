//! Compressed frames, for connections that cross a network (the relay, Tailscale, this
//! network and SSH): a frame's body starts with a byte that says what follows. Small messages
//! go as they are; the rest are deflated through one compression context per connection and
//! direction, flushed at each message's end (permessage-deflate's scheme, as
//! `context takeover`), so a small update that repeats the keys and text of the ones before it
//! shrinks far more than it would alone. A compressed message longer than [`CHUNK`] is cut
//! into several frames, so a slow link shows progress, and the other side knows it's alive,
//! while a big snapshot arrives. Pure Rust (`miniz_oxide`), so the web app decodes it too.

use anyhow::{Context as _, Result, bail, ensure};
use flate2::{Compress, Compression, Decompress, FlushCompress, FlushDecompress, Status};

use super::MAX_FRAME_SIZE;

/// Messages shorter than this go as they are: a ping or a short event gains too little.
pub const COMPRESS_FROM: usize = 64;
/// The most a compressed frame carries; a message's longer output is split.
pub const CHUNK: usize = 64 * 1024;
/// Deflate's level: 6 (zlib's default) gives about 20% less than 1 for streamed JSON, for
/// about three times the time, which any link slower than a fast LAN pays back.
const LEVEL: u32 = 6;

/// The body is the message's JSON, as is.
const RAW: u8 = 0;
/// The body ends a message's deflated bytes.
const DEFLATED: u8 = 1;
/// The body is part of a message's deflated bytes, which more frames finish.
const DEFLATED_PART: u8 = 2;
/// What a sync flush ends with: left off the wire, put back before inflating.
const SYNC_TAIL: [u8; 4] = [0, 0, 0xff, 0xff];

/// Turns the messages one side sends into frame bodies.
pub struct Compressor {
    deflate: Compress,
}

impl Default for Compressor {
    fn default() -> Self {
        Self::new()
    }
}

impl Compressor {
    pub fn new() -> Self {
        Self {
            deflate: Compress::new(Compression::new(LEVEL), false),
        }
    }

    /// The bodies of the frames carrying `json`, in order.
    pub fn encode(&mut self, json: &[u8]) -> Result<Vec<Vec<u8>>> {
        if json.len() < COMPRESS_FROM {
            let mut body = Vec::with_capacity(json.len() + 1);
            body.push(RAW);
            body.extend_from_slice(json);
            return Ok(vec![body]);
        }
        let deflated = self.deflate(json)?;
        let mut chunks = deflated.chunks(CHUNK).peekable();
        let mut bodies = Vec::new();
        while let Some(chunk) = chunks.next() {
            let kind = if chunks.peek().is_some() {
                DEFLATED_PART
            } else {
                DEFLATED
            };
            let mut body = Vec::with_capacity(chunk.len() + 1);
            body.push(kind);
            body.extend_from_slice(chunk);
            bodies.push(body);
        }
        Ok(bodies)
    }

    /// Deflates `input` and flushes, without the flush's tail.
    fn deflate(&mut self, input: &[u8]) -> Result<Vec<u8>> {
        let mut output = Vec::with_capacity(input.len() / 3 + 64);
        let start = self.deflate.total_in();
        loop {
            let consumed = usize::try_from(self.deflate.total_in() - start)?;
            if output.capacity() - output.len() < 64 {
                output.reserve(output.capacity().max(1024));
            }
            let written = output.len();
            self.deflate
                .compress_vec(&input[consumed..], &mut output, FlushCompress::Sync)
                .context("compressing a message")?;
            let now_consumed = usize::try_from(self.deflate.total_in() - start)?;
            // Done once it took everything and had room left: the flush is written out.
            if now_consumed == input.len() && output.len() < output.capacity() {
                break;
            }
            ensure!(
                now_consumed > consumed || output.len() > written,
                "compressing a message stalled"
            );
        }
        ensure!(output.ends_with(&SYNC_TAIL), "a flush that didn't end");
        output.truncate(output.len() - SYNC_TAIL.len());
        Ok(output)
    }
}

/// Turns frame bodies back into the messages the other side sent.
pub struct Decompressor {
    inflate: Decompress,
    /// What a message's earlier frames inflated to, until its last frame.
    message: Vec<u8>,
    in_message: bool,
}

impl Default for Decompressor {
    fn default() -> Self {
        Self::new()
    }
}

impl Decompressor {
    pub fn new() -> Self {
        Self {
            inflate: Decompress::new(false),
            message: Vec::new(),
            in_message: false,
        }
    }

    /// Takes one frame's body: the message's JSON once its last frame came.
    pub fn decode(&mut self, body: &[u8]) -> Result<Option<Vec<u8>>> {
        let (&kind, rest) = body.split_first().context("an empty frame")?;
        match kind {
            RAW => {
                ensure!(!self.in_message, "a whole message inside another");
                Ok(Some(rest.to_vec()))
            }
            DEFLATED_PART => {
                self.in_message = true;
                self.inflate(rest)?;
                Ok(None)
            }
            DEFLATED => {
                self.inflate(rest)?;
                self.inflate(&SYNC_TAIL)?;
                self.in_message = false;
                Ok(Some(std::mem::take(&mut self.message)))
            }
            other => bail!("a frame of an unknown kind ({other})"),
        }
    }

    fn inflate(&mut self, input: &[u8]) -> Result<()> {
        let start = self.inflate.total_in();
        loop {
            let consumed = usize::try_from(self.inflate.total_in() - start)?;
            if self.message.capacity() - self.message.len() < 1024 {
                // Never far past the limit, whatever a frame claims to inflate to.
                let room = (input.len() * 4)
                    .max(self.message.capacity())
                    .max(4096)
                    .min(MAX_FRAME_SIZE + 1 - self.message.len().min(MAX_FRAME_SIZE));
                self.message.reserve(room.max(1));
            }
            let written = self.message.len();
            let status = self
                .inflate
                .decompress_vec(&input[consumed..], &mut self.message, FlushDecompress::Sync)
                .context("decompressing a message")?;
            ensure!(
                self.message.len() <= MAX_FRAME_SIZE,
                "a message over the limit"
            );
            let now_consumed = usize::try_from(self.inflate.total_in() - start)?;
            if status == Status::StreamEnd {
                bail!("the compressed stream ended");
            }
            // Done once it took everything and had room left: nothing more is held back.
            if now_consumed == input.len()
                && (self.message.len() < self.message.capacity() || status == Status::BufError)
            {
                return Ok(());
            }
            ensure!(
                now_consumed > consumed || self.message.len() > written,
                "decompressing a message stalled"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round_trip(compressor: &mut Compressor, decompressor: &mut Decompressor, json: &[u8]) {
        let bodies = compressor.encode(json).expect("encodes");
        let (last, parts) = bodies.split_last().expect("a frame");
        for part in parts {
            assert_eq!(part[0], DEFLATED_PART);
            assert!(part.len() <= CHUNK + 1);
            assert_eq!(decompressor.decode(part).expect("decodes"), None);
        }
        assert_eq!(
            decompressor.decode(last).expect("decodes").as_deref(),
            Some(json)
        );
    }

    fn sample(seed: u64, length: usize) -> Vec<u8> {
        // Text that compresses somewhat, as prose and tool output do.
        let words = [
            "agent",
            "thread",
            "\"entries\":",
            "cargo",
            "test",
            "{\"id\":",
            "ok",
        ];
        let mut state = seed;
        let mut text = Vec::with_capacity(length);
        while text.len() < length {
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            let word = words[(state >> 33) as usize % words.len()];
            text.extend_from_slice(word.as_bytes());
            text.push(b' ');
            if (state >> 20).is_multiple_of(7) {
                text.extend_from_slice(format!("{}", state % 100_000).as_bytes());
            }
        }
        text.truncate(length);
        text
    }

    #[test]
    fn messages_round_trip_through_one_context() {
        let mut compressor = Compressor::new();
        let mut decompressor = Decompressor::new();
        for (seed, length) in [(1, 10), (2, 63), (3, 64), (4, 2_000), (5, 300_000), (6, 0)] {
            round_trip(&mut compressor, &mut decompressor, &sample(seed, length));
        }
        // Bytes that don't compress at all, longer than a chunk.
        let noise: Vec<u8> = (0..200_000u32)
            .map(|index| (index.wrapping_mul(2654435761) >> 13) as u8)
            .collect();
        round_trip(&mut compressor, &mut decompressor, &noise);
        round_trip(&mut compressor, &mut decompressor, &sample(7, 5_000));
    }

    #[test]
    fn small_messages_go_raw_and_repeated_ones_shrink() {
        let mut compressor = Compressor::new();
        let small = compressor.encode(b"{\"Ping\":null}").expect("encodes");
        assert_eq!(small, vec![b"\x00{\"Ping\":null}".to_vec()]);
        let update = br#"{"Event":{"Thread":{"connection":{"Thread":7},"update":{"text":"Hello there, the build passed"}}}}"#;
        let first = compressor.encode(update).expect("encodes");
        let again = compressor.encode(update).expect("encodes");
        assert!(again[0].len() < first[0].len() / 3, "{first:?} {again:?}");
    }

    #[test]
    fn a_frame_out_of_order_is_refused() {
        let mut decompressor = Decompressor::new();
        assert!(decompressor.decode(&[]).is_err());
        assert!(decompressor.decode(&[9, 1, 2]).is_err());
        let mut compressor = Compressor::new();
        let bodies = compressor.encode(&sample(1, 400_000)).expect("encodes");
        assert!(bodies.len() > 1);
        decompressor.decode(&bodies[0]).expect("decodes");
        assert!(decompressor.decode(b"\x00{}").is_err());
    }
}
