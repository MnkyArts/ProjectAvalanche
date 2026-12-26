pub const SLOT_5: [i32; 6] = [29, 29, 32, 32, 32, 32];

pub const BUFFER: usize = 10;

pub const FORMATS: std::ops::RangeInclusive<i32> = 26..=34;

pub fn split(seconds: i64) -> (i32, i32, i32) {
    let low = |v: i64| i64::from(v as i32);
    let hours = low(seconds.wrapping_div(3600));
    let rest = seconds.wrapping_sub(low(hours.wrapping_mul(3600)));
    let minutes = low(rest.wrapping_div(60));
    let secs = low(rest).wrapping_sub(minutes.wrapping_mul(60));
    (hours as i32, minutes as i32, secs as i32)
}

pub fn countdown(seconds: i64) -> String {
    let (h, m, s) = split(seconds);
    let text = three_fields(h, m, s);
    let mut buf = [0u8; BUFFER];
    Sink::new(&mut buf).write(text.as_bytes());
    terminate(&mut buf, text.len());
    let end = buf.iter().position(|&b| b == 0).unwrap_or(BUFFER);
    String::from_utf8_lossy(&buf[..end]).into_owned()
}

fn three_fields(h: i32, m: i32, s: i32) -> String {
    format!("{h}:{m:02}:{s:02}")
}

pub struct Sink<'a> {
    buf: &'a mut [u8],
    pos: usize,
    full: bool,
}

impl<'a> Sink<'a> {
    pub fn new(buf: &'a mut [u8]) -> Self {
        Sink { buf, pos: 0, full: false }
    }

    pub fn write(&mut self, src: &[u8]) -> usize {
        if self.full {
            return 0;
        }
        let room = self.buf.len().saturating_sub(self.pos);
        let n = if src.len() <= room {
            src.len()
        } else {
            self.full = true;
            let mut n = 0;
            while let Some(&lead) = src.get(n) {
                let step = match lead {
                    0..=0xC1 => 1,
                    0xC2..=0xDF => 2,
                    0xE0..=0xEF => 3,
                    _ => break,
                };
                if n + step > room {
                    break;
                }
                n += step;
            }
            n
        };
        if let (Some(dst), Some(part)) = (self.buf.get_mut(self.pos..self.pos + n), src.get(..n)) {
            dst.copy_from_slice(part);
        }
        self.pos += n;
        n
    }
}

pub fn terminate(buf: &mut [u8], total: usize) {
    let at = if total < buf.len() { Some(total) } else { buf.len().checked_sub(1) };
    if let Some(b) = at.and_then(|at| buf.get_mut(at)) {
        *b = 0;
    }
}

pub fn countdown_text(format: i32, hours: i32, minutes: i32, seconds: i32) -> Option<String> {
    let (h, m, s) = (hours, minutes, seconds);
    Some(match format {
        26 => {
            let (hour, suffix) = match h.cmp(&12) {
                std::cmp::Ordering::Less => (h, "am"),
                std::cmp::Ordering::Equal => (h, "pm"),
                std::cmp::Ordering::Greater => (h.wrapping_sub(12), "pm"),
            };
            format!("{hour}:{m:02} {suffix}")
        }
        27 => format!("{h}:{m:02}"),
        28..=30 | 32 => three_fields(h, m, s),
        31 => format!("{h}h{m:02}'{s:02}"),
        33 | 34 => format!("{h}.{m:02}.{s:02}"),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_split_has_no_days_and_the_formats_read_from_the_image() {
        assert_eq!(split(3 * 86_400 + 2 * 3600 + 5 * 60 + 9), (74, 5, 9));
        assert_eq!(split(59), (0, 0, 59));
        let (h, m, s) = split(13 * 3600 + 7 * 60 + 3);
        assert_eq!(countdown_text(26, h, m, s).as_deref(), Some("1:07 pm"));
        assert_eq!(countdown_text(26, 12, 0, 0).as_deref(), Some("12:00 pm"));
        assert_eq!(countdown_text(26, 0, 0, 0).as_deref(), Some("0:00 am"));
        assert_eq!(countdown_text(27, h, m, s).as_deref(), Some("13:07"));
        for f in [28, 29, 30, 32] {
            assert_eq!(countdown_text(f, h, m, s).as_deref(), Some("13:07:03"));
        }
        assert_eq!(countdown_text(31, h, m, s).as_deref(), Some("13h07'03"));
        assert_eq!(countdown_text(33, 74, 5, 9).as_deref(), Some("74.05.09"));
        assert_eq!(countdown_text(34, 0, 0, 0).as_deref(), Some("0.00.00"));
        assert!(FORMATS.clone().all(|f| countdown_text(f, 1, 2, 3).is_some()));
        assert_eq!((countdown_text(25, 1, 2, 3), countdown_text(35, 1, 2, 3)), (None, None));
    }

    #[test]
    fn the_countdown_reads_hours_minutes_seconds_cut_to_the_buffer() {
        for seconds in [0, 59, 13 * 3600 + 7 * 60 + 3, 74 * 3600 + 5 * 60 + 9] {
            let (h, m, s) = split(seconds);
            assert!(SLOT_5.iter().all(|&f| countdown_text(f, h, m, s) == Some(three_fields(h, m, s))));
        }
        assert_eq!(countdown(13 * 3600 + 7 * 60 + 3), "13:07:03");
        assert_eq!(countdown(86_340), "23:59:00");
        assert_eq!(countdown(999 * 3600 + 59 * 60 + 59), "999:59:59");
        assert_eq!(countdown(1000 * 3600), "1000:00:0");
        assert_eq!(split(3_600_000_000), (1_000_000, 71_582_788, 16));
        assert_eq!(countdown(3_600_000_000), "1000000:7");
        assert_eq!(split(i64::MAX), (1_011_703_407, -572_662_276, -1));
        assert_eq!(countdown(i64::MAX), "101170340");
    }

    #[test]
    fn the_writer_copies_whole_sequences_until_full() {
        let mut buf = [0xEEu8; 4];
        let mut sink = Sink::new(&mut buf);
        assert_eq!(sink.write(b"ab"), 2);
        assert_eq!(sink.write(&[0xC3, 0xA9, 0xC3, 0xA9]), 2);
        assert_eq!(sink.write(b"x"), 0);
        assert_eq!(buf, [b'a', b'b', 0xC3, 0xA9]);
        terminate(&mut buf, 7);
        assert_eq!(buf, [b'a', b'b', 0xC3, 0]);
        let mut buf = [0xEEu8; 4];
        let mut sink = Sink::new(&mut buf);
        assert_eq!((sink.write(b"a"), sink.write(&[0xE2, 0x82, 0xAC, b'A'])), (1, 3));
        assert_eq!(buf, [b'a', 0xE2, 0x82, 0xAC]);
        let mut buf = [0xEEu8; 4];
        let mut sink = Sink::new(&mut buf);
        assert_eq!((sink.write(b"ab"), sink.write(&[0xE2, 0x82, 0xAC]), sink.write(b"c")), (2, 0, 0));
        terminate(&mut buf, 6);
        assert_eq!(buf, [b'a', b'b', 0xEE, 0]);
        let mut buf = [0xEEu8; 4];
        assert_eq!(Sink::new(&mut buf).write(&[0xF0, 0x9F, 0x98, 0x80, b'A']), 0);
        let mut buf = [0xEEu8; 3];
        assert_eq!(Sink::new(&mut buf).write(&[0x80, 0xC1, b'A', b'B']), 3);
        assert_eq!(buf, [0x80, 0xC1, b'A']);
        let mut buf = [0xEEu8; 4];
        assert_eq!(Sink::new(&mut buf).write(b"ab"), 2);
        terminate(&mut buf, 2);
        assert_eq!(buf, [b'a', b'b', 0, 0xEE]);
        let mut empty = [0u8; 0];
        assert_eq!(Sink::new(&mut empty).write(b"a"), 0);
        terminate(&mut empty, 1);
    }
}
