pub fn fnv1(bytes: &[u8]) -> u32 {
    bytes.iter().fold(0x811C_9DC5u32, |hash, &byte| hash.wrapping_mul(0x0100_0193) ^ u32::from(byte))
}

pub fn strtoul(text: &str) -> u32 {
    strto(text.as_bytes(), true) as u32
}

pub fn strtol(text: &str) -> i32 {
    strto(text.as_bytes(), false) as u32 as i32
}

fn strto(text: &[u8], unsigned: bool) -> u64 {
    let mut bytes = text.iter().copied().skip_while(|&b| matches!(b, 0x09..=0x0D | 0x20 | 0xA0)).peekable();
    let minus = match bytes.peek() {
        Some(b'-') => {
            bytes.next();
            true
        }
        Some(b'+') => {
            bytes.next();
            false
        }
        _ => false,
    };
    let (mut value, mut any, mut overflow) = (0u64, false, false);
    for digit in bytes.map_while(|b| b.is_ascii_digit().then(|| u64::from(b - b'0'))) {
        any = true;
        match value.checked_mul(10).and_then(|v| v.checked_add(digit)) {
            Some(next) => value = next,
            None => overflow = true,
        }
    }
    if !any {
        return 0;
    }
    let signed_range = !unsigned && ((minus && value > 1 << 63) || (!minus && value > i64::MAX as u64));
    if overflow || signed_range {
        value = match (unsigned, minus) {
            (true, _) => u64::MAX,
            (false, true) => 1 << 63,
            (false, false) => i64::MAX as u64,
        };
    }
    if minus { value.wrapping_neg() } else { value }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hash_is_fnv1_and_case_sensitive() {
        assert_eq!(fnv1(b""), 0x811C_9DC5);
        assert_eq!(fnv1(b"a"), 0x050C_5D7E);
        assert_ne!(fnv1(b"score"), fnv1(b"SCORE"));
    }

    #[test]
    fn values_read_as_the_crt_reads_them() {
        assert_eq!(strtoul("51234"), 51_234);
        assert_eq!(strtoul(" \t+17x"), 17);
        assert_eq!(strtoul("x17"), 0);
        assert_eq!(strtoul(""), 0);
        assert_eq!(strtoul("4294967301"), 5);
        assert_eq!(strtoul("-1"), u32::MAX);
        assert_eq!(strtoul("99999999999999999999"), u32::MAX);
        assert_eq!(strtoul("-99999999999999999999"), 1);
        assert_eq!(strtol("-1"), -1);
        assert_eq!(strtol("1234567"), 1_234_567);
        assert_eq!(strtol("9223372036854775808"), -1);
        assert_eq!(strtol("-9223372036854775809"), 0);
        assert_eq!(strtol("2147483648"), i32::MIN);
        assert_eq!(strtol("\u{a0}5"), 0);
    }
}
