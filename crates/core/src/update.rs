//! Comparing our version with the latest GitHub release. The download lives
//! in the app; this module only reads the answer.

/// The release tag in GitHub's "latest release" reply, e.g. "v0.2.0".
pub fn latest_tag(json: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    v.get("tag_name")?.as_str().map(str::to_owned)
}

fn parse(v: &str) -> Option<[u32; 3]> {
    let v = v.trim().trim_start_matches('v');
    let mut parts = v.split('.').map(|p| p.parse::<u32>().ok());
    let out = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(out)
}

/// Whether `tag` is a newer release than `current`. Anything that isn't
/// a plain x.y.z version (a pre-release, say) never counts as newer.
pub fn is_newer(current: &str, tag: &str) -> bool {
    matches!((parse(current), parse(tag)), (Some(c), Some(t)) if t > c)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        assert!(is_newer("0.1.0", "v0.1.1"));
        assert!(is_newer("0.9.0", "0.10.0"), "numbers, not text");
        assert!(is_newer("0.9.9", "v1.0.0"));
        assert!(!is_newer("0.2.0", "v0.2.0"));
        assert!(!is_newer("0.2.0", "v0.1.9"));
        for odd in ["", "v1", "1.2", "1.2.3.4", "v2.0.0-beta", "nightly"] {
            assert!(!is_newer("0.1.0", odd), "{odd}");
        }
        assert!(!is_newer("dev", "v1.0.0"));
    }

    #[test]
    fn tags() {
        assert_eq!(latest_tag(r#"{"tag_name":"v0.2.0","name":"x"}"#).as_deref(), Some("v0.2.0"));
        assert_eq!(latest_tag(r#"{"message":"Not Found"}"#), None);
        assert_eq!(latest_tag(r#"{"tag_name":5}"#), None);
        assert_eq!(latest_tag("nope"), None);
    }
}
