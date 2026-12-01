//! Allocation-bounded recovery of tag 1 from an otherwise invalid request.
pub(super) fn uuid(s: &str) -> bool {
    uuid::Uuid::parse_str(s).is_ok_and(|id| id.hyphenated().to_string() == s)
}

fn varint(bytes: &[u8], pos: &mut usize) -> Option<u64> {
    let mut value = 0u64;
    for shift in (0..70).step_by(7) {
        let b = *bytes.get(*pos)?;
        *pos += 1;
        if shift == 63 && b > 1 {
            return None;
        }
        value |= u64::from(b & 127) << shift;
        if b < 128 {
            return Some(value);
        }
    }
    None
}

pub(super) fn recover(bytes: &[u8]) -> String {
    let mut pos = 0;
    let mut id = "";
    while pos < bytes.len() {
        let Some(tag) = varint(bytes, &mut pos) else {
            break;
        };
        if tag >> 3 == 0 || tag >> 3 > 0x1fff_ffff {
            break;
        }
        // Last singular field wins. A malformed later tag 1 invalidates the
        // earlier UUID too; do not accidentally correlate using a stale value.
        if tag >> 3 == 1 {
            id = "";
            if tag != 10 {
                break;
            }
        }
        let size = match tag & 7 {
            0 => {
                if varint(bytes, &mut pos).is_none() {
                    break;
                }
                continue;
            }
            1 => 8,
            2 => {
                let Some(len) = varint(bytes, &mut pos).and_then(|n| usize::try_from(n).ok())
                else {
                    break;
                };
                len
            }
            5 => 4,
            _ => break, // Never recurse into arbitrary unknown groups or bodies.
        };
        let Some(end) = pos.checked_add(size).filter(|n| *n <= bytes.len()) else {
            break;
        };
        if tag == 10 {
            id = if size == 36 {
                std::str::from_utf8(&bytes[pos..end])
                    .ok()
                    .filter(|s| uuid(s))
                    .unwrap_or("")
            } else {
                ""
            };
        }
        pos = end;
    }
    id.into()
}
