//! Read and write 32 kHz, 16-bit, stereo PCM WAV files (left channel first).

use crate::config::FS;

fn u16_at(b: &[u8], i: usize) -> u16 {
    u16::from_le_bytes([b[i], b[i + 1]])
}

fn u32_at(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]])
}

/// Decode WAV bytes. Returns (left, right) in -1..1, or an error text.
pub fn parse_wav(b: &[u8]) -> Result<(Vec<f64>, Vec<f64>), String> {
    if b.len() < 12 {
        return Err("file is too short for a WAV header".to_string());
    }
    if &b[0..4] != b"RIFF" {
        return Err("file does not start with RIFF id".to_string());
    }
    if &b[8..12] != b"WAVE" {
        return Err("not a WAVE file".to_string());
    }
    // (channels, rate, bits) from the fmt chunk.
    let mut fmt: Option<(u16, u32, u16)> = None;
    let mut pos = 12usize;
    while pos + 8 <= b.len() {
        let id = &b[pos..pos + 4];
        let size = u32_at(b, pos + 4) as usize;
        let body = pos + 8;
        if id == b"fmt " {
            if size < 16 || body + 16 > b.len() {
                return Err("fmt chunk is too short".to_string());
            }
            let tag = u16_at(b, body);
            if tag != 1 && tag != 0xfffe {
                return Err(format!("unknown format: {}", tag));
            }
            fmt = Some((u16_at(b, body + 2), u32_at(b, body + 4), u16_at(b, body + 14)));
        } else if id == b"data" {
            let (channels, rate, bits) = match fmt {
                Some(f) => f,
                None => return Err("data chunk before fmt chunk".to_string()),
            };
            if channels != 2 {
                return Err(format!("need 2 channels, found {}", channels));
            }
            if bits != 16 {
                return Err("need 16-bit PCM".to_string());
            }
            if rate as usize != FS {
                return Err(format!("need {} Hz, found {} Hz", FS, rate));
            }
            let end = if body + size < b.len() { body + size } else { b.len() };
            let data = &b[body..end];
            let frames = data.len() / 4;
            let mut left = Vec::with_capacity(frames);
            let mut right = Vec::with_capacity(frames);
            for f in 0..frames {
                let i = f * 4;
                left.push(i16::from_le_bytes([data[i], data[i + 1]]) as f64 / 32768.0);
                right.push(i16::from_le_bytes([data[i + 2], data[i + 3]]) as f64 / 32768.0);
            }
            return Ok((left, right));
        }
        pos = body + size + (size & 1);
    }
    Err("fmt chunk and/or data chunk missing".to_string())
}

/// Read a WAV file. The error text starts with the path.
pub fn read_wav(path: &str) -> Result<(Vec<f64>, Vec<f64>), String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {}", path, e))?;
    parse_wav(&bytes).map_err(|e| format!("{}: {}", path, e))
}

/// Quantize one sample to 16 bits (round half to even, as the original).
pub fn quantize(x: f64) -> i16 {
    (x.clamp(-1.0, 1.0) * 32767.0).round_ties_even() as i16
}

/// Encode a stereo WAV file with a plain 44-byte header.
pub fn encode_wav(left: &[f64], right: &[f64]) -> Vec<u8> {
    let data_len = (left.len() * 4) as u32;
    let mut b: Vec<u8> = Vec::with_capacity(44 + data_len as usize);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data_len).to_le_bytes());
    b.extend_from_slice(b"WAVE");
    b.extend_from_slice(b"fmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes()); // PCM
    b.extend_from_slice(&2u16.to_le_bytes()); // channels
    b.extend_from_slice(&(FS as u32).to_le_bytes());
    b.extend_from_slice(&((FS * 4) as u32).to_le_bytes()); // bytes per second
    b.extend_from_slice(&4u16.to_le_bytes()); // block align
    b.extend_from_slice(&16u16.to_le_bytes()); // bits
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data_len.to_le_bytes());
    for i in 0..left.len() {
        b.extend_from_slice(&quantize(left[i]).to_le_bytes());
        b.extend_from_slice(&quantize(right[i]).to_le_bytes());
    }
    b
}

/// Write a stereo WAV file.
pub fn write_wav(path: &str, left: &[f64], right: &[f64]) -> std::io::Result<()> {
    std::fs::write(path, encode_wav(left, right))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(channels: u16, rate: u32, bits: u16, frames: usize) -> Vec<u8> {
        let block = channels as u32 * bits as u32 / 8;
        let data_len = frames as u32 * block;
        let mut b = Vec::new();
        b.extend_from_slice(b"RIFF");
        b.extend_from_slice(&(36 + data_len).to_le_bytes());
        b.extend_from_slice(b"WAVEfmt ");
        b.extend_from_slice(&16u32.to_le_bytes());
        b.extend_from_slice(&1u16.to_le_bytes());
        b.extend_from_slice(&channels.to_le_bytes());
        b.extend_from_slice(&rate.to_le_bytes());
        b.extend_from_slice(&(rate * block).to_le_bytes());
        b.extend_from_slice(&(block as u16).to_le_bytes());
        b.extend_from_slice(&bits.to_le_bytes());
        b.extend_from_slice(b"data");
        b.extend_from_slice(&data_len.to_le_bytes());
        b.extend(std::iter::repeat(0u8).take(data_len as usize));
        b
    }

    #[test]
    fn round_trip() {
        let bytes = encode_wav(&[0.5, -0.5, 0.25], &[0.0, 0.1, -0.1]);
        assert_eq!(bytes.len(), 44 + 12);
        let (l, r) = parse_wav(&bytes).unwrap();
        assert!((l[0] - 0.5).abs() < 1e-3);
        assert!((r[2] + 0.1).abs() < 1e-3);
        assert_eq!(quantize(2.0), 32767);
        assert_eq!(quantize(-2.0), -32767);
        assert_eq!(quantize(0.5 / 32767.0), 0); // half to even
    }

    #[test]
    fn rejects_bad_format() {
        assert!(parse_wav(&header(1, 32000, 16, 100)).unwrap_err().contains("2 channels"));
        assert!(parse_wav(&header(2, 44100, 16, 100)).unwrap_err().contains("44100"));
        assert!(parse_wav(&header(2, 32000, 8, 100)).unwrap_err().contains("16-bit"));
        assert!(parse_wav(&[]).is_err());
        assert!(parse_wav(b"{\"not\": \"a wav file\"}").is_err());
        assert!(parse_wav(&header(2, 32000, 16, 10)).is_ok());
    }
}
