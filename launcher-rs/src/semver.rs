//! "1.10.0" > "1.9.3", and an official "1.2.0" > a beta build "1.2.0-dev" (same rule as semver.js).
fn parse(v: &str) -> [u64; 3] {
    let v = v.strip_prefix('v').unwrap_or(v);
    let mut out = [0u64; 3];
    let mut it = v.splitn(3, '.');
    for slot in out.iter_mut() {
        let Some(part) = it.next() else { return [0; 3] };
        let digits: String = part.chars().take_while(|c| c.is_ascii_digit()).collect();
        if digits.is_empty() {
            return [0; 3];
        }
        *slot = digits.parse().unwrap_or(0);
    }
    out
}

pub fn is_newer(latest: &str, current: &str) -> bool {
    let (a, b) = (parse(latest), parse(current));
    for i in 0..3 {
        if a[i] != b[i] {
            return a[i] > b[i];
        }
    }
    current.contains('-') && !latest.contains('-')
}

#[cfg(test)]
mod tests {
    use super::is_newer;
    #[test]
    fn order() {
        assert!(is_newer("1.10.0", "1.9.3"));
        assert!(is_newer("v2.0.0", "1.5.0"));
        assert!(is_newer("1.2.0", "1.2.0-dev"));
        assert!(!is_newer("1.2.0-dev", "1.2.0"));
        assert!(!is_newer("1.2.0", "1.2.0"));
        assert!(!is_newer("garbage", "1.0.0"));
    }
}
