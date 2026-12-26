use crate::common::{Invalid, Reason, invalid};

pub const IMAGE_BYTES: usize = 0x46B70;

const fn zlib_bound(n: usize) -> usize {
    n + (n >> 12) + (n >> 14) + (n >> 25) + 13
}

pub const MAX_FILE_BYTES: usize = 8 + zlib_bound(IMAGE_BYTES);

pub const LOAD_BUFFER_BYTES: usize = 290_000;

pub const CONTAINER_MAGIC: [u8; 4] = *b"GCMP";
pub const IMAGE_MAGIC: [u8; 4] = *b"GHST";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileKind {
    Container,
    Image,
}

pub fn check_file(bytes: &[u8]) -> Result<FileKind, Invalid> {
    if bytes.len() > LOAD_BUFFER_BYTES {
        return Err(invalid("ghost", Reason::TooLong { max: LOAD_BUFFER_BYTES, got: bytes.len() }));
    }
    match bytes {
        [s0, s1, s2, s3, m0, m1, m2, m3, cmf, flg, _, ..] if [*m0, *m1, *m2, *m3] == CONTAINER_MAGIC => {
            let stored = u32::from_be_bytes([*s0, *s1, *s2, *s3]);
            if usize::try_from(stored).ok() != Some(IMAGE_BYTES) {
                return Err(invalid("ghost", Reason::Inconsistent("the container's size is not the image's")));
            }
            let header = u16::from_be_bytes([*cmf, *flg]);
            let deflate = cmf & 0x0F == 8 && cmf >> 4 <= 7;
            if !deflate || header % 31 != 0 || flg & 0x20 != 0 {
                return Err(invalid("ghost", Reason::Inconsistent("the container holds no zlib stream")));
            }
            Ok(FileKind::Container)
        }
        [_, _, _, _, m0, m1, m2, m3, ..] if [*m0, *m1, *m2, *m3] == IMAGE_MAGIC => {
            if bytes.len() != IMAGE_BYTES {
                return Err(invalid("ghost", Reason::Inconsistent("an image is 0x46B70 bytes")));
            }
            Ok(FileKind::Image)
        }
        _ => Err(invalid("ghost", Reason::Inconsistent("neither a GCMP container nor a GHST image"))),
    }
}
