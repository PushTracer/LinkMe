//! Explicit, bounded public settings. Secret fields cannot be serialized.
//! Consumers choose an isolated v2 destination. No credential store access here.
const KEYS: [&str; 8] = [
    "server_addr",
    "target_id",
    "force_relay",
    "direct_only",
    "dark_mode",
    "custom_bitrate_mbps",
    "target_fps",
    "download_dir",
];
#[derive(Clone, Default, PartialEq, Eq)]
pub struct PublicPrefs(std::collections::BTreeMap<&'static str, String>);
impl PublicPrefs {
    pub fn parse(src: &str) -> Self {
        let mut value = Self::default();
        if src.len() > 65536 {
            return value;
        }
        for line in src.lines() {
            if let Some((k, v)) = line.split_once('=') {
                value.set(k.trim(), v);
            }
        }
        if value.get("direct_only") == Some("1") {
            value.set("force_relay", "0");
        }
        value
    }
    pub fn set(&mut self, key: &str, val: &str) -> bool {
        let Some(&known) = KEYS.iter().find(|&&k| k == key) else {
            return false;
        };
        if val.len() > 4096 || val.chars().any(char::is_control) {
            return false;
        }
        let v = val.trim();
        let normalized = match key {
            "force_relay" | "direct_only" | "dark_mode" if !matches!(v, "0" | "1") => return false,
            "target_fps" => match v.parse::<u8>() {
                Ok(n) => n.clamp(15, 60).to_string(),
                Err(_) => return false,
            },
            "custom_bitrate_mbps" if !v.is_empty() => match v.parse::<f32>() {
                Ok(n) if (0.5..=200.0).contains(&n) => n.to_string(),
                _ => return false,
            },
            "server_addr" if !v.is_empty() && v.parse::<std::net::SocketAddr>().is_err() => {
                return false
            }
            "target_id"
                if v.len() > 128 || !v.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') =>
            {
                return false
            }
            _ => v.to_owned(),
        };
        self.0.insert(known, normalized);
        true
    }
    pub fn get(&self, key: &str) -> Option<&str> {
        self.0.get(key).map(String::as_str)
    }
    pub fn entries(&self) -> impl Iterator<Item = (&'static str, &str)> {
        self.0.iter().map(|(&k, v)| (k, v.as_str()))
    }
    pub fn text(&self) -> String {
        use std::fmt::Write;
        let mut text = String::new();
        for (k, v) in self.entries() {
            let _ = writeln!(text, "{k}={v}");
        }
        text
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn legacy_plaintext_is_quarantined_without_losing_safe_fields() {
        let p=PublicPrefs::parse("host_pin=not-a-secret\ntarget_pin=another-placeholder\npin=sample\ntarget_id=ABC234\nserver_addr=[::1]:4500\ntarget_fps=120\ndownload_dir=D:/家庭/收件=a\nforce_relay=1\ndirect_only=1\n");
        assert_eq!(p.get("target_fps"), Some("60"));
        assert_eq!(p.get("download_dir"), Some("D:/家庭/收件=a"));
        assert_eq!(p.get("force_relay"), Some("0"));
        assert_eq!(p.get("direct_only"), Some("1"));
        let text = p.text();
        assert!(!text.contains("pin"));
        assert!(!text.contains("placeholder"));
        assert!(p == PublicPrefs::parse(&text));
    }
    #[test]
    fn reject_newlines_urls_and_non_finite_settings() {
        let mut p = PublicPrefs::default();
        for (k, v) in [
            ("host_pin", "x"),
            ("download_dir", "folder\ntarget_pin=x"),
            ("dark_mode", "yes"),
            ("target_id", "ABC\u{0}DEF"),
            ("target_id", "key:value"),
            ("server_addr", "https://peer.invalid/"),
            ("custom_bitrate_mbps", "NaN"),
            ("custom_bitrate_mbps", "0.3"),
        ] {
            assert!(!p.set(k, v));
        }
        assert_eq!(p.text(), "");
        assert!(PublicPrefs::parse(&"x".repeat(66000)).text().is_empty());
    }
}
