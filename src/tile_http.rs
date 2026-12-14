//! Keep the validator on the PNG itself: eviction and atomic replacement remove it too.
use super::{Error, TILE_MAX, WEEK, body};
use std::{
    fs::File,
    time::{Duration, SystemTime},
};
const XATTR: &str = "user.enzmaps.http";
pub(super) const TRAILER: &str =
    "\\n%header{etag}\\n%header{last-modified}\\n%header{cache-control}\\n%{http_code}";
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Policy {
    pub seconds: u64,
    pub validator: Option<String>,
}
impl Default for Policy {
    fn default() -> Self {
        Self {
            seconds: WEEK,
            validator: None,
        }
    }
}
fn header(etag: &str, modified: &str) -> Option<String> {
    let tag = etag.strip_prefix("W/").unwrap_or(etag);
    if let Some(t) = tag.strip_prefix('"').and_then(|v| v.strip_suffix('"'))
        && (1..=96).contains(&t.len())
        && t.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_.:-".contains(&b))
    {
        return Some(format!("If-None-Match: {etag}"));
    }
    (modified.len() == 29
        && modified.ends_with(" GMT")
        && modified
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b" ,:".contains(&b)))
    .then(|| format!("If-Modified-Since: {modified}"))
}
fn age(cc: &str, default: u64) -> u64 {
    let mut age = default;
    for item in cc.split(',').map(str::trim) {
        let directive = item.to_ascii_lowercase();
        if matches!(
            directive.split('=').next(),
            Some("no-store" | "no-cache" | "private")
        ) {
            return 0;
        }
        if let Some(v) = directive.strip_prefix("max-age=") {
            age = v.trim_matches('"').parse::<u64>().unwrap_or(0).min(WEEK);
        }
    }
    age
}
impl Policy {
    pub fn until(&self, start: SystemTime) -> SystemTime {
        start + Duration::from_secs(self.seconds)
    }
    pub fn save(&self, f: &File) -> bool {
        let value = format!(
            "{}\n{}",
            self.seconds,
            self.validator.as_deref().unwrap_or("")
        );
        rustix::fs::fsetxattr(f, XATTR, value.as_bytes(), rustix::fs::XattrFlags::empty()).is_ok()
    }
    pub fn load(f: &File) -> Self {
        let mut buf = [0u8; 160];
        let Ok(n) = rustix::fs::fgetxattr(f, XATTR, &mut buf[..]) else {
            return Self::default();
        };
        let Some((seconds, v)) = std::str::from_utf8(&buf[..n])
            .ok()
            .and_then(|s| s.split_once('\n'))
        else {
            return Self::default();
        };
        let validator = header(
            v.strip_prefix("If-None-Match: ").unwrap_or(""),
            v.strip_prefix("If-Modified-Since: ").unwrap_or(""),
        );
        Self {
            seconds: seconds.parse::<u64>().unwrap_or(0).min(WEEK),
            validator,
        }
    }
}
pub(super) fn unpack(
    raw: &[u8],
    prior: Option<(Vec<u8>, Policy)>,
) -> Result<(Vec<u8>, Policy, bool), Error> {
    let unchanged = raw.ends_with(b"\n304");
    let input = if unchanged {
        &raw[..raw.len() - 4]
    } else {
        body(raw, TILE_MAX + 1024)?
    };
    let mut parts = input.rsplitn(4, |b| *b == b'\n');
    let mut field =
        || std::str::from_utf8(parts.next().ok_or(Error::Format)?).map_err(|_| Error::Format);
    let cc = field()?;
    let modified = field()?;
    let tag = field()?;
    let payload = parts
        .next()
        .filter(|p| p.len() <= TILE_MAX)
        .ok_or(Error::Format)?;
    let (bytes, old) = if unchanged {
        if !payload.is_empty() {
            return Err(Error::Format);
        }
        prior
            .filter(|(_, p)| p.validator.is_some())
            .ok_or(Error::Format)?
    } else {
        (payload.to_vec(), Policy::default())
    };
    let policy = Policy {
        seconds: age(cc, old.seconds),
        validator: header(tag, modified).or(old.validator),
    };
    Ok((bytes, policy, !unchanged))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn validators_reuse_only_the_conditional_body_and_honor_no_store() {
        let (png, p, fresh) =
            unpack(b"test\nplot\n\"abc123\"\n\npublic, max-age=3600\n200", None).unwrap();
        assert_eq!(png, b"test\nplot");
        assert!(fresh);
        assert_eq!(p.seconds, 3600);
        assert_eq!(p.validator.as_deref(), Some("If-None-Match: \"abc123\""));
        let reply = b"\n\n\nmax-age=7200\n304";
        assert!(unpack(reply, None).is_err());
        let (same, q, download) = unpack(reply, Some((png.clone(), p.clone()))).unwrap();
        assert_eq!(same, png);
        assert!(!download);
        assert_eq!(q.seconds, 7200);
        assert_eq!(q.validator, p.validator);
        assert_eq!(age("MAX-AGE=300, no-store", WEEK), 0);
        assert_eq!(age("", WEEK), WEEK);
        assert_eq!(header("\"bad\r\ninvalid\"", ""), None);
        assert!(
            header("", "Wed, 21 Oct 2015 07:28:00 GMT")
                .unwrap()
                .starts_with("If-Modified-Since: ")
        );
        assert_eq!(unpack(b"\n\n\n\n429", None), Err(Error::RateLimited));
    }
}
