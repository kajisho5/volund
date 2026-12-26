//! Writes WAV files for the tests

/// 16 and 24 bits are whole numbers, 32 and 64 floating point
pub fn bytes(rate: u32, sound: &[Vec<f32>], bits: u16) -> Vec<u8> {
    let (channels, wide) = (sound.len() as u16, bits / 8);
    let mut data = Vec::new();
    for i in 0..sound[0].len() {
        for x in sound.iter().map(|channel| channel[i]) {
            match bits {
                16 => data.extend(((f64::from(x) * 32768.0).round().clamp(-32768.0, 32767.0) as i16).to_le_bytes()),
                24 => data.extend(&((f64::from(x) * 8_388_608.0).round().clamp(-8_388_608.0, 8_388_607.0) as i32).to_le_bytes()[..3]),
                32 => data.extend(x.to_le_bytes()),
                _ => data.extend(f64::from(x).to_le_bytes()),
            }
        }
    }
    let mut out = Vec::new();
    out.extend(b"RIFF");
    out.extend((36 + data.len() as u32).to_le_bytes());
    out.extend(b"WAVEfmt \x10\x00\x00\x00");
    out.extend(if bits < 32 { 1_u16 } else { 3 }.to_le_bytes());
    out.extend(channels.to_le_bytes());
    out.extend(rate.to_le_bytes());
    out.extend((rate * u32::from(channels * wide)).to_le_bytes());
    out.extend((channels * wide).to_le_bytes());
    out.extend(bits.to_le_bytes());
    out.extend(b"data");
    out.extend((data.len() as u32).to_le_bytes());
    out.extend(data);
    out
}
