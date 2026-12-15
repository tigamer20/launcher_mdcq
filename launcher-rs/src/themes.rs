//! Special themes (Hiver, Noël, Pâques...): which ones the admin website turned on (`pack.themes`) and which one
//! the launcher shows, from the player's `settings.specialTheme`. Same rules as the Electron launcher.
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Theme { Winter, Christmas, Easter, Spring, Summer, Fall, Halloween }

impl Theme {
    /// Order of the admin website and of the Paramètres picker.
    pub const ALL: [Theme; 7] = [Theme::Winter, Theme::Christmas, Theme::Easter, Theme::Spring, Theme::Summer, Theme::Fall, Theme::Halloween];
    /// "Automatique" shows the first enabled theme of this list (holidays before seasons).
    pub const PRIORITY: [Theme; 7] = [Theme::Halloween, Theme::Christmas, Theme::Easter, Theme::Winter, Theme::Fall, Theme::Summer, Theme::Spring];

    pub fn key(self) -> &'static str {
        match self {
            Theme::Winter => "winter",
            Theme::Christmas => "christmas",
            Theme::Easter => "easter",
            Theme::Spring => "spring",
            Theme::Summer => "summer",
            Theme::Fall => "fall",
            Theme::Halloween => "halloween",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Theme::Winter => "Hiver",
            Theme::Christmas => "Noël",
            Theme::Easter => "Pâques",
            Theme::Spring => "Printemps",
            Theme::Summer => "Été",
            Theme::Fall => "Automne",
            Theme::Halloween => "Halloween",
        }
    }

    pub fn from_key(key: &str) -> Option<Theme> {
        Theme::ALL.into_iter().find(|t| t.key() == key)
    }

    fn index(self) -> usize {
        Theme::ALL.iter().position(|t| *t == self).unwrap_or(0)
    }

    /// Without a `themes` field (old pack.json): only winter, as before themes existed.
    fn default_on(self) -> bool {
        self == Theme::Winter
    }
}

/// `pack.themes`: missing field or key -> default, non-boolean value -> default for that key, unknown keys ignored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Enabled([bool; 7]);

impl Default for Enabled {
    fn default() -> Self {
        Enabled(Theme::ALL.map(Theme::default_on))
    }
}

impl Enabled {
    pub fn from_value(value: &Value) -> Self {
        let map = value.as_object();
        Enabled(Theme::ALL.map(|t| map.and_then(|m| m.get(t.key())).and_then(Value::as_bool).unwrap_or(t.default_on())))
    }

    pub fn is_on(&self, theme: Theme) -> bool {
        self.0[theme.index()]
    }

    /// Enabled themes in the picker's order.
    pub fn list(&self) -> Vec<Theme> {
        Theme::ALL.into_iter().filter(|t| self.is_on(*t)).collect()
    }

    #[cfg(test)]
    pub fn only(themes: &[Theme]) -> Self {
        Enabled(Theme::ALL.map(|t| themes.contains(&t)))
    }
}

impl<'de> Deserialize<'de> for Enabled {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Ok(Enabled::from_value(&Value::deserialize(d)?))
    }
}

impl Serialize for Enabled {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let map: Map<String, Value> = Theme::ALL.into_iter().map(|t| (t.key().to_string(), Value::Bool(self.is_on(t)))).collect();
        map.serialize(s)
    }
}

/// The player's `settings.specialTheme`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice { Auto, Off, Pick(Theme) }

impl Choice {
    pub fn key(self) -> &'static str {
        match self { Choice::Auto => "auto", Choice::Off => "none", Choice::Pick(t) => t.key() }
    }
}

/// 'auto' | 'none' | <key>, default 'auto'. Players who turned the winter style off before themes existed
/// (`winter.style` 'base', or 'classic' written by early Rust builds) and never picked a theme get 'none'.
pub fn choice(settings: &Value) -> Choice {
    match settings.get("specialTheme") {
        Some(Value::String(key)) => match key.as_str() {
            "none" => Choice::Off,
            other => Theme::from_key(other).map_or(Choice::Auto, Choice::Pick),
        },
        Some(_) => Choice::Auto,
        None => match settings.get("winter").and_then(|w| w.get("style")).and_then(Value::as_str) {
            Some("base" | "classic") => Choice::Off,
            _ => Choice::Auto,
        },
    }
}

/// The theme to show: a pick the admin disabled falls back to 'auto'; 'none' or nothing enabled shows no theme.
pub fn select(enabled: &Enabled, choice: Choice) -> Option<Theme> {
    match choice {
        Choice::Off => None,
        Choice::Pick(theme) if enabled.is_on(theme) => Some(theme),
        Choice::Pick(_) | Choice::Auto => Theme::PRIORITY.into_iter().find(|t| enabled.is_on(*t)),
    }
}

pub fn active(enabled: &Enabled, settings: &Value) -> Option<Theme> {
    select(enabled, choice(settings))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn pack_themes_default_and_tolerate_bad_values() {
        assert_eq!(Enabled::from_value(&Value::Null).list(), vec![Theme::Winter]);
        assert_eq!(Enabled::from_value(&json!("oui")).list(), vec![Theme::Winter]);
        assert_eq!(Enabled::from_value(&json!({})).list(), vec![Theme::Winter]);
        let parsed = Enabled::from_value(&json!({ "winter": false, "christmas": true, "easter": "yes", "spring": 1, "halloween": true, "unknown": true }));
        assert_eq!(parsed.list(), vec![Theme::Christmas, Theme::Halloween]);
        let parsed = Enabled::from_value(&json!({ "winter": "no", "fall": true }));
        assert_eq!(parsed.list(), vec![Theme::Winter, Theme::Fall]);
        // Round trip through the manifest's serde.
        let back: Enabled = serde_json::from_value(serde_json::to_value(parsed).unwrap()).unwrap();
        assert_eq!(back, parsed);
    }

    #[test]
    fn keys_and_labels() {
        for t in Theme::ALL { assert_eq!(Theme::from_key(t.key()), Some(t)); }
        assert_eq!(Theme::from_key("auto"), None);
        assert_eq!(Theme::Christmas.label(), "Noël");
        assert_eq!(Theme::Easter.label(), "Pâques");
        assert_eq!(Theme::Summer.label(), "Été");
    }

    #[test]
    fn selection_rule() {
        let defaults = Enabled::default();
        // Defaults: winter on, player on auto.
        assert_eq!(active(&defaults, &json!({})), Some(Theme::Winter));
        assert_eq!(active(&defaults, &json!({ "specialTheme": "auto" })), Some(Theme::Winter));
        // Auto follows the priority order.
        let many = Enabled::only(&[Theme::Spring, Theme::Winter, Theme::Christmas, Theme::Halloween]);
        assert_eq!(active(&many, &json!({ "specialTheme": "auto" })), Some(Theme::Halloween));
        let seasons = Enabled::only(&[Theme::Spring, Theme::Summer, Theme::Fall]);
        assert_eq!(active(&seasons, &json!({})), Some(Theme::Fall));
        assert_eq!(active(&Enabled::only(&[Theme::Easter, Theme::Winter]), &json!({})), Some(Theme::Easter));
        // A pick the admin enabled wins; a disabled pick falls back to auto.
        assert_eq!(active(&many, &json!({ "specialTheme": "spring" })), Some(Theme::Spring));
        assert_eq!(active(&many, &json!({ "specialTheme": "summer" })), Some(Theme::Halloween));
        assert_eq!(active(&many, &json!({ "specialTheme": "bogus" })), Some(Theme::Halloween));
        assert_eq!(active(&many, &json!({ "specialTheme": 3 })), Some(Theme::Halloween));
        // None, or no theme enabled.
        assert_eq!(active(&many, &json!({ "specialTheme": "none" })), None);
        let nothing = Enabled::only(&[]);
        assert_eq!(active(&nothing, &json!({ "specialTheme": "auto" })), None);
        assert_eq!(active(&nothing, &json!({ "specialTheme": "winter" })), None);
        // Legacy winter.style 'base' without specialTheme means no theme; specialTheme wins once set.
        assert_eq!(active(&defaults, &json!({ "winter": { "style": "base" } })), None);
        assert_eq!(active(&defaults, &json!({ "winter": { "style": "classic" } })), None);
        assert_eq!(active(&defaults, &json!({ "winter": { "style": "winter" } })), Some(Theme::Winter));
        assert_eq!(active(&defaults, &json!({ "winter": { "style": "base" }, "specialTheme": "auto" })), Some(Theme::Winter));
        assert_eq!(choice(&json!({ "specialTheme": "christmas" })), Choice::Pick(Theme::Christmas));
        assert_eq!(Choice::Pick(Theme::Fall).key(), "fall");
    }
}
