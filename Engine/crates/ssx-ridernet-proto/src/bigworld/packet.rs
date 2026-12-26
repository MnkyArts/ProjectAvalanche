pub const HEADER_BYTES: usize = 0x18;
pub const MIN_STREAM_BYTES: usize = 0x19;
pub const HEARTBEAT_BYTES: usize = 8;
pub const SEND_BUFFER_BYTES: usize = 0x1F4;
pub const HEARTBEAT_BUFFER_BYTES: usize = 0x32;
pub const RECEIVE_BYTES: usize = 0x12C;
pub const POSI_BYTES: usize = 12;
pub const GMPY_BYTES: usize = 0xF0;
pub const STREAM_BYTES: usize = HEADER_BYTES + 1 + POSI_BYTES + 1 + GMPY_BYTES + 1;

const MAGIC: u32 = 0xB301_0000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    Heartbeat = 0,
    Stream = 1,
}

pub fn fctidz(f: f32) -> i64 {
    if f.is_nan() || f64::from(f) < -9_223_372_036_854_775_808.0 {
        i64::MIN
    } else if f64::from(f) >= 9_223_372_036_854_775_808.0 {
        i64::MAX
    } else {
        f64::from(f).trunc() as i64
    }
}

pub fn fctidz_low(f: f32) -> u32 {
    fctidz(f) as u32
}

fn srw(x: u32, n: u32) -> u32 {
    if n & 0x20 != 0 { 0 } else { x >> (n & 0x1F) }
}

fn slw(x: u32, n: u32) -> u32 {
    if n & 0x20 != 0 { 0 } else { x << (n & 0x1F) }
}

pub fn pack_position(p: [f32; 3], base: f32, bits: i32, shift: i32) -> u32 {
    let (bits, shift) = (bits as u32, shift as u32);
    let q = |c: f32| srw(fctidz_low(c - base), shift);
    slw(q(p[1]), bits.wrapping_shl(1)) | slw(q(p[0]), bits) | q(p[2])
}

pub fn send_scale(period: f32, min_period: f32, max_period: f32) -> f32 {
    let f1 = (period - min_period) / (max_period - min_period);
    let f31 = if -f1 >= 0.0 { 0.0 } else { f1 };
    if 1.0 - f31 >= 0.0 { f31 } else { 1.0 }
}

pub fn scale_byte(scale: f32) -> u8 {
    let word = fctidz_low(scale * 255.0);
    if word > 0xFF { 0xFF } else { word as u8 }
}

pub fn period_ms(byte: u8, min_period: f32, max_period: f32) -> i64 {
    let f6 = (max_period - min_period) * f32::from(byte);
    let f5 = f6.mul_add(f32::from_bits(0x3B80_8081), min_period);
    fctidz(f5 * 1000.0)
}

pub fn pack(kind: Kind, time: u64, id: u32, packed: u32, scale: f32, records: &[&[u8]], buffer_len: usize) -> Vec<u8> {
    if buffer_len < MIN_STREAM_BYTES {
        return Vec::new();
    }
    let mut buffer = vec![0u8; buffer_len];
    buffer[0..4].copy_from_slice(&(MAGIC | (kind as u32) << 8).to_le_bytes());
    buffer[4..8].copy_from_slice(&id.to_le_bytes());
    buffer[8..16].copy_from_slice(&time.to_le_bytes());
    buffer[16..20].copy_from_slice(&packed.to_le_bytes());
    buffer[20] = scale_byte(scale);
    let mut cursor = HEADER_BYTES;
    for record in records {
        let n = record.len();
        if (buffer_len - cursor) < n + 1 {
            continue;
        }
        let take = n & 0xFF;
        buffer[cursor] = take as u8;
        buffer[cursor + 1..cursor + 1 + take].copy_from_slice(&record[..take]);
        cursor += 1 + take;
        if cursor < buffer_len {
            buffer[cursor] = 0;
        }
    }
    let len = match kind {
        Kind::Heartbeat => HEARTBEAT_BYTES,
        Kind::Stream => (cursor + 1).min(buffer_len),
    };
    buffer.truncate(len);
    buffer
}

pub fn heartbeat(id: u32) -> [u8; HEARTBEAT_BYTES] {
    let mut packet = [0u8; HEARTBEAT_BYTES];
    packet[0..4].copy_from_slice(&MAGIC.to_le_bytes());
    packet[4..8].copy_from_slice(&id.to_le_bytes());
    packet
}

pub fn accepts(bytes: &[u8]) -> Option<Kind> {
    if bytes.len() < HEARTBEAT_BYTES {
        return None;
    }
    let word = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    if word & 0xFFFF_0000 != MAGIC {
        return None;
    }
    match (word >> 8) & 0xFF {
        0 => Some(Kind::Heartbeat),
        1 if bytes.len() >= MIN_STREAM_BYTES => Some(Kind::Stream),
        _ => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stream<'a> {
    bytes: &'a [u8],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Record<'a> {
    pub index: usize,
    pub payload: &'a [u8],
}

impl<'a> Stream<'a> {
    pub fn new(bytes: &'a [u8]) -> Option<Self> {
        (accepts(bytes) == Some(Kind::Stream)).then_some(Self { bytes })
    }

    fn word(&self, at: usize) -> u32 {
        u32::from_le_bytes([self.bytes[at], self.bytes[at + 1], self.bytes[at + 2], self.bytes[at + 3]])
    }

    pub fn sender(&self) -> u32 {
        self.word(4)
    }

    pub fn time(&self) -> u64 {
        u64::from(self.word(8)) | (u64::from(self.word(12)) << 32)
    }

    pub fn packed(&self) -> u32 {
        self.word(16)
    }

    pub fn scale(&self) -> u8 {
        self.bytes[20]
    }

    pub fn bytes(&self) -> &'a [u8] {
        self.bytes
    }

    pub fn records(&self) -> Records<'a> {
        Records { bytes: self.bytes, cursor: HEADER_BYTES, end: self.bytes.len() - 1, index: 0 }
    }

    pub fn first_records(&self, keep: usize) -> Vec<u8> {
        let mut end = HEADER_BYTES;
        for record in self.records().take(keep) {
            end += 1 + record.payload.len();
        }
        let mut out = self.bytes[..end.min(self.bytes.len())].to_vec();
        out.push(0);
        out
    }
}

#[derive(Debug, Clone)]
pub struct Records<'a> {
    bytes: &'a [u8],
    cursor: usize,
    end: usize,
    index: usize,
}

impl<'a> Iterator for Records<'a> {
    type Item = Record<'a>;

    fn next(&mut self) -> Option<Record<'a>> {
        if self.cursor >= self.end {
            return None;
        }
        let n = usize::from(self.bytes[self.cursor]);
        let start = self.cursor + 1;
        let payload = self.bytes.get(start..start + n)?;
        let record = Record { index: self.index, payload };
        self.index += 1;
        self.cursor = (start + n).min(self.end);
        Some(record)
    }
}
