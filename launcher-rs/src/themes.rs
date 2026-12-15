//! Special themes (v2, design/THEMES-V2.md): the admin website turns built-in themes on, orders them by priority and
//! creates custom ones (`pack.themes`); the launcher shows the first enabled theme of that order. The player only has
//! the « Effets visuels » switch (`settings.themeEffects`). Same sanitizing rules as the admin site and Electron.
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{json, Map, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Theme { Winter, Christmas, Easter, Spring, Summer, Fall, Halloween }

impl Theme {
    /// Order of the v1 booleans in `pack.themes`.
    pub const ALL: [Theme; 7] = [Theme::Winter, Theme::Christmas, Theme::Easter, Theme::Spring, Theme::Summer, Theme::Fall, Theme::Halloween];
    /// Default priority (holidays before seasons), used when `order` is missing and to append missing built-ins.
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

/// The v1 booleans: missing field or key -> default, non-boolean value -> default for that key.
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
}

/// `#rrggbb` as RGB.
pub type Rgb = [u8; 3];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind { Snow, Petals, Leaves, Confetti, Eggs, Stars, Sparkles, Fireflies, Bats, Embers, Image }

impl Kind {
    const ALL: [Kind; 11] = [Kind::Snow, Kind::Petals, Kind::Leaves, Kind::Confetti, Kind::Eggs, Kind::Stars, Kind::Sparkles, Kind::Fireflies, Kind::Bats, Kind::Embers, Kind::Image];

    pub fn key(self) -> &'static str {
        match self {
            Kind::Snow => "snow",
            Kind::Petals => "petals",
            Kind::Leaves => "leaves",
            Kind::Confetti => "confetti",
            Kind::Eggs => "eggs",
            Kind::Stars => "stars",
            Kind::Sparkles => "sparkles",
            Kind::Fireflies => "fireflies",
            Kind::Bats => "bats",
            Kind::Embers => "embers",
            Kind::Image => "image",
        }
    }

    fn from_key(key: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.key() == key)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction { Down, Up, Left, Right, Float }

impl Direction {
    const ALL: [Direction; 5] = [Direction::Down, Direction::Up, Direction::Left, Direction::Right, Direction::Float];

    pub fn key(self) -> &'static str {
        match self { Direction::Down => "down", Direction::Up => "up", Direction::Left => "left", Direction::Right => "right", Direction::Float => "float" }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Corner { TopLeft, TopRight }

impl Corner {
    pub fn key(self) -> &'static str {
        match self { Corner::TopLeft => "top-left", Corner::TopRight => "top-right" }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Particles {
    pub kind: Kind,
    /// `theme-assets/<sha256>.<ext>` for `Kind::Image`.
    pub image: Option<String>,
    /// Image layers only: the emoji the admin rendered to that image (admin UI only, at most 8 chars).
    pub emoji: Option<String>,
    /// Empty: the kind's own colours.
    pub colors: Vec<Rgb>,
    pub count: u32,
    pub size: [f32; 2],
    pub speed: f32,
    pub wind: f32,
    pub direction: Direction,
    pub spin: bool,
    pub sway: f32,
    pub opacity: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Layer {
    Particles(Particles),
    Garland { colors: Vec<Rgb> },
    Fog { color: Rgb, opacity: f32 },
    Glow { corner: Corner, color: Rgb, rays: bool },
    Moon,
    Aurora { colors: Vec<Rgb> },
}

#[derive(Clone, Debug, PartialEq)]
pub struct CustomTheme {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub accent: Option<Rgb>,
    pub tint: Option<Rgb>,
    pub tint_strength: f32,
    pub layers: Vec<Layer>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ThemeId { Builtin(Theme), Custom(String) }

impl ThemeId {
    pub fn key(&self) -> &str {
        match self { ThemeId::Builtin(t) => t.key(), ThemeId::Custom(id) => id }
    }
}

/// The theme to draw.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Active<'a> { Builtin(Theme), Custom(&'a CustomTheme) }

impl Active<'_> {
    pub fn key(&self) -> &str {
        match self { Active::Builtin(t) => t.key(), Active::Custom(c) => &c.id }
    }
}

/// Sanitized `pack.themes`.
#[derive(Clone, Debug, PartialEq)]
pub struct Themes {
    pub enabled: Enabled,
    pub order: Vec<ThemeId>,
    pub custom: Vec<CustomTheme>,
}

impl Default for Themes {
    fn default() -> Self {
        Themes::from_value(&Value::Null)
    }
}

// Ranges and defaults of the contract (fields it leaves without a default use these, shared with Electron).
pub const MAX_LAYERS: usize = 8;
pub const MAX_COLORS: usize = 6;
pub const MAX_COUNT: u32 = 300;
const DEFAULT_TINT_STRENGTH: f32 = 0.3;
const DEFAULT_COUNT: u32 = 80;
pub const MAX_CUSTOM: usize = 50;
const DEFAULT_SIZE: [f32; 2] = [6.0, 12.0];
const DEFAULT_SWAY: f32 = 0.3;
const DEFAULT_FOG: (Rgb, f32) = ([255, 255, 255], 0.4);
const DEFAULT_GLOW: Rgb = [255, 210, 122];

impl Themes {
    pub fn from_value(value: &Value) -> Self {
        let enabled = Enabled::from_value(value);
        let map = value.as_object();
        let mut custom: Vec<CustomTheme> = Vec::new();
        for item in map.and_then(|m| m.get("custom")).and_then(Value::as_array).into_iter().flatten() {
            if let Some(theme) = CustomTheme::from_value(item) {
                if custom.len() < MAX_CUSTOM && !custom.iter().any(|c| c.id == theme.id) { custom.push(theme); }
            }
        }
        // Known ids in the given order, then missing built-ins (default priority), then missing custom themes.
        let mut order: Vec<ThemeId> = Vec::new();
        for key in map.and_then(|m| m.get("order")).and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str) {
            let id = match Theme::from_key(key) {
                Some(t) => ThemeId::Builtin(t),
                None if custom.iter().any(|c| c.id == key) => ThemeId::Custom(key.to_string()),
                None => continue,
            };
            if !order.contains(&id) { order.push(id); }
        }
        for t in Theme::PRIORITY {
            if !order.contains(&ThemeId::Builtin(t)) { order.push(ThemeId::Builtin(t)); }
        }
        for c in &custom {
            let id = ThemeId::Custom(c.id.clone());
            if !order.contains(&id) { order.push(id); }
        }
        Themes { enabled, order, custom }
    }

    fn custom_theme(&self, id: &str) -> Option<&CustomTheme> {
        self.custom.iter().find(|c| c.id == id)
    }

    /// First theme of `order` that is on; None: base look.
    pub fn active(&self) -> Option<Active<'_>> {
        self.order.iter().find_map(|id| match id {
            ThemeId::Builtin(t) => self.enabled.is_on(*t).then_some(Active::Builtin(*t)),
            ThemeId::Custom(key) => self.custom_theme(key).filter(|c| c.enabled).map(Active::Custom),
        })
    }

    /// What the launcher shows: nothing when the player turned « Effets visuels » off.
    pub fn shown(&self, settings: &Value) -> Option<Active<'_>> {
        if effects_on(settings) { self.active() } else { None }
    }

    pub fn to_value(&self) -> Value {
        let mut map: Map<String, Value> = Theme::ALL.into_iter().map(|t| (t.key().to_string(), Value::Bool(self.enabled.is_on(t)))).collect();
        map.insert("order".into(), Value::Array(self.order.iter().map(|id| Value::String(id.key().to_string())).collect()));
        map.insert("custom".into(), Value::Array(self.custom.iter().map(CustomTheme::to_value).collect()));
        Value::Object(map)
    }
}

impl<'de> Deserialize<'de> for Themes {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Ok(Themes::from_value(&Value::deserialize(d)?))
    }
}

impl Serialize for Themes {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        self.to_value().serialize(s)
    }
}

/// `^c-[a-z0-9-]{1,40}$`
pub fn valid_custom_id(id: &str) -> bool {
    let Some(rest) = id.strip_prefix("c-") else { return false };
    (1..=40).contains(&rest.len()) && rest.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// `^theme-assets/[0-9a-f]{64}\.(png|webp|jpg)$`
pub fn valid_image_path(path: &str) -> bool {
    let Some(file) = path.strip_prefix("theme-assets/") else { return false };
    let Some((hash, ext)) = file.split_once('.') else { return false };
    hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) && matches!(ext, "png" | "webp" | "jpg")
}

/// `#rrggbb` (either case).
pub fn parse_color(value: &Value) -> Option<Rgb> {
    let hex = value.as_str()?.strip_prefix('#')?;
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) { return None; }
    let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
    Some([byte(0)?, byte(2)?, byte(4)?])
}

fn color_string(c: Rgb) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

/// Up to MAX_COLORS valid colours, invalid entries dropped.
fn colors(value: Option<&Value>) -> Vec<Rgb> {
    value.and_then(Value::as_array).into_iter().flatten().filter_map(parse_color).take(MAX_COLORS).collect()
}

fn colors_value(colors: &[Rgb]) -> Value {
    Value::Array(colors.iter().map(|c| Value::String(color_string(*c))).collect())
}

/// A finite number clamped to min..=max, else the default.
fn number(value: Option<&Value>, min: f32, max: f32, default: f32) -> f32 {
    match value.and_then(Value::as_f64) {
        Some(n) if n.is_finite() => (n as f32).clamp(min, max),
        _ => default,
    }
}

fn boolean(value: Option<&Value>, default: bool) -> bool {
    value.and_then(Value::as_bool).unwrap_or(default)
}

/// Round to 2 decimals so the JSON stays readable (f32 -> f64 adds noise).
fn num_value(n: f32) -> Value {
    json!(((n as f64) * 1000.0).round() / 1000.0)
}

impl CustomTheme {
    fn from_value(value: &Value) -> Option<CustomTheme> {
        let map = value.as_object()?;
        let id = map.get("id").and_then(Value::as_str).filter(|id| valid_custom_id(id))?.to_string();
        let name: String = map.get("name").and_then(Value::as_str).map(str::trim).unwrap_or("").chars().take(40).collect();
        let layers = map.get("layers").and_then(Value::as_array).into_iter().flatten().filter_map(Layer::from_value).take(MAX_LAYERS).collect();
        Some(CustomTheme {
            name: if name.is_empty() { id.clone() } else { name },
            id,
            enabled: boolean(map.get("enabled"), false),
            accent: map.get("accent").and_then(parse_color),
            tint: map.get("tint").and_then(parse_color),
            tint_strength: number(map.get("tintStrength"), 0.0, 1.0, DEFAULT_TINT_STRENGTH),
            layers,
        })
    }

    fn to_value(&self) -> Value {
        let mut map = Map::new();
        map.insert("id".into(), json!(self.id));
        map.insert("name".into(), json!(self.name));
        map.insert("enabled".into(), json!(self.enabled));
        if let Some(c) = self.accent { map.insert("accent".into(), json!(color_string(c))); }
        if let Some(c) = self.tint { map.insert("tint".into(), json!(color_string(c))); }
        map.insert("tintStrength".into(), num_value(self.tint_strength));
        map.insert("layers".into(), Value::Array(self.layers.iter().map(Layer::to_value).collect()));
        Value::Object(map)
    }
}

impl Layer {
    fn from_value(value: &Value) -> Option<Layer> {
        let map = value.as_object()?;
        Some(match map.get("type").and_then(Value::as_str)? {
            "particles" => Layer::Particles(Particles::from_map(map)?),
            "garland" => Layer::Garland { colors: colors(map.get("colors")) },
            "fog" => Layer::Fog { color: map.get("color").and_then(parse_color).unwrap_or(DEFAULT_FOG.0), opacity: number(map.get("opacity"), 0.05, 1.0, DEFAULT_FOG.1) },
            "glow" => Layer::Glow {
                corner: if map.get("corner").and_then(Value::as_str) == Some("top-left") { Corner::TopLeft } else { Corner::TopRight },
                color: map.get("color").and_then(parse_color).unwrap_or(DEFAULT_GLOW),
                rays: boolean(map.get("rays"), false),
            },
            "moon" => Layer::Moon,
            "aurora" => Layer::Aurora { colors: colors(map.get("colors")) },
            _ => return None,
        })
    }

    fn to_value(&self) -> Value {
        match self {
            Layer::Particles(p) => p.to_value(),
            Layer::Garland { colors } => json!({ "type": "garland", "colors": colors_value(colors) }),
            Layer::Fog { color, opacity } => json!({ "type": "fog", "color": color_string(*color), "opacity": num_value(*opacity) }),
            Layer::Glow { corner, color, rays } => json!({ "type": "glow", "corner": corner.key(), "color": color_string(*color), "rays": rays }),
            Layer::Moon => json!({ "type": "moon" }),
            Layer::Aurora { colors } => json!({ "type": "aurora", "colors": colors_value(colors) }),
        }
    }
}

impl Particles {
    fn from_map(map: &Map<String, Value>) -> Option<Particles> {
        let kind = Kind::from_key(map.get("kind").and_then(Value::as_str)?)?;
        let image = match kind {
            Kind::Image => Some(map.get("image").and_then(Value::as_str).filter(|p| valid_image_path(p))?.to_string()),
            _ => None,
        };
        let emoji = match kind {
            Kind::Image => map.get("emoji").and_then(Value::as_str).filter(|e| !e.is_empty() && e.chars().count() <= 8).map(str::to_string),
            _ => None,
        };
        let size = match map.get("size").and_then(Value::as_array).map(Vec::as_slice) {
            Some([a, b]) if a.as_f64().is_some_and(f64::is_finite) && b.as_f64().is_some_and(f64::is_finite) => {
                let (a, b) = (number(Some(a), 2.0, 96.0, DEFAULT_SIZE[0]), number(Some(b), 2.0, 96.0, DEFAULT_SIZE[1]));
                [a.min(b), a.max(b)]
            }
            _ => DEFAULT_SIZE,
        };
        let direction = map.get("direction").and_then(Value::as_str).and_then(|d| Direction::ALL.into_iter().find(|x| x.key() == d)).unwrap_or(Direction::Down);
        Some(Particles {
            kind,
            image,
            emoji,
            colors: colors(map.get("colors")),
            count: number(map.get("count"), 0.0, MAX_COUNT as f32, DEFAULT_COUNT as f32).round() as u32,
            size,
            speed: number(map.get("speed"), 0.0, 3.0, 1.0),
            wind: number(map.get("wind"), -1.0, 1.0, 0.0),
            direction,
            spin: boolean(map.get("spin"), false),
            sway: number(map.get("sway"), 0.0, 1.0, DEFAULT_SWAY),
            opacity: number(map.get("opacity"), 0.05, 1.0, 1.0),
        })
    }

    fn to_value(&self) -> Value {
        let mut map = Map::new();
        map.insert("type".into(), json!("particles"));
        map.insert("kind".into(), json!(self.kind.key()));
        if let Some(image) = &self.image { map.insert("image".into(), json!(image)); }
        if let Some(emoji) = &self.emoji { map.insert("emoji".into(), json!(emoji)); }
        map.insert("colors".into(), colors_value(&self.colors));
        map.insert("count".into(), json!(self.count));
        map.insert("size".into(), json!([num_value(self.size[0]), num_value(self.size[1])]));
        map.insert("speed".into(), num_value(self.speed));
        map.insert("wind".into(), num_value(self.wind));
        map.insert("direction".into(), json!(self.direction.key()));
        map.insert("spin".into(), json!(self.spin));
        map.insert("sway".into(), num_value(self.sway));
        map.insert("opacity".into(), num_value(self.opacity));
        Value::Object(map)
    }
}

/// `settings.themeEffects` (bool, default true): the « Effets visuels » switch.
pub fn effects_on(settings: &Value) -> bool {
    settings.get("themeEffects").and_then(Value::as_bool).unwrap_or(true)
}

/// Legacy: without `themeEffects`, players who had turned effects off (`specialTheme` "none" or `winter.style`
/// "base") start with the switch off. `saved` is settings.json as written, before the defaults are merged.
pub fn legacy_effects_off(saved: &Map<String, Value>) -> bool {
    !saved.contains_key("themeEffects")
        && (saved.get("specialTheme").and_then(Value::as_str) == Some("none")
            || saved.get("winter").and_then(|w| w.get("style")).and_then(Value::as_str) == Some("base"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const HASH: &str = "9f2c5e8d1a0b4c7d9f2c5e8d1a0b4c7d9f2c5e8d1a0b4c7d9f2c5e8d1a0b4ce1";

    fn ids(t: &Themes) -> Vec<&str> {
        t.order.iter().map(ThemeId::key).collect()
    }

    fn custom(id: &str, enabled: bool) -> Value {
        json!({ "id": id, "name": "Test", "enabled": enabled, "layers": [] })
    }

    fn layers(list: Value) -> Vec<Layer> {
        Themes::from_value(&json!({ "custom": [{ "id": "c-x", "layers": list }] })).custom[0].layers.clone()
    }

    fn particles(layer: Value) -> Option<Particles> {
        match layers(json!([layer])).first() { Some(Layer::Particles(p)) => Some(p.clone()), _ => None }
    }

    #[test]
    fn missing_or_garbage_themes_give_v1_defaults() {
        for value in [Value::Null, json!("oui"), json!(3), json!([]), json!({})] {
            let t = Themes::from_value(&value);
            assert_eq!(t.enabled, Enabled::default());
            assert_eq!(ids(&t), ["halloween", "christmas", "easter", "winter", "fall", "summer", "spring"]);
            assert!(t.custom.is_empty());
            assert_eq!(t.active(), Some(Active::Builtin(Theme::Winter)));
        }
        assert_eq!(Themes::default(), Themes::from_value(&Value::Null));
    }

    #[test]
    fn v1_booleans_tolerate_bad_values() {
        let t = Themes::from_value(&json!({ "winter": false, "christmas": true, "easter": "yes", "spring": 1, "halloween": true, "unknown": true }));
        let on: Vec<Theme> = Theme::ALL.into_iter().filter(|x| t.enabled.is_on(*x)).collect();
        assert_eq!(on, vec![Theme::Christmas, Theme::Halloween]);
        let t = Themes::from_value(&json!({ "winter": "no", "fall": true }));
        assert!(t.enabled.is_on(Theme::Winter) && t.enabled.is_on(Theme::Fall));
    }

    #[test]
    fn order_merge() {
        let t = Themes::from_value(&json!({
            "order": ["c-b", "spring", "nope", 4, null, "spring", "c-missing", "winter", "c-b", "c-bad id"],
            "custom": [custom("c-a", true), custom("c-b", false), custom("c-c", true)]
        }));
        // Known ids kept in order (no unknowns, no duplicates), missing built-ins by default priority, then customs.
        assert_eq!(ids(&t), ["c-b", "spring", "winter", "halloween", "christmas", "easter", "fall", "summer", "c-a", "c-c"]);
        // Non-array order -> default priority then customs in array order.
        let t = Themes::from_value(&json!({ "order": "halloween", "custom": [custom("c-z", true), custom("c-y", true)] }));
        assert_eq!(ids(&t), ["halloween", "christmas", "easter", "winter", "fall", "summer", "spring", "c-z", "c-y"]);
    }

    #[test]
    fn custom_ids_are_validated() {
        let t = Themes::from_value(&json!({ "custom": [
            custom("c-ok", true), custom("c-ok", false), custom("winter", true), custom("c-", true), custom("c-UP", true),
            custom("x-abc", true), custom(&format!("c-{}", "a".repeat(41)), true), custom(&format!("c-{}", "a".repeat(40)), true),
            custom("c-a_b", true), json!({ "id": 5 }), json!("c-str"), json!({ "name": "no id" }), custom("c-9-x", true)
        ] }));
        let got: Vec<&str> = t.custom.iter().map(|c| c.id.as_str()).collect();
        let long = format!("c-{}", "a".repeat(40));
        assert_eq!(got, vec!["c-ok", long.as_str(), "c-9-x"]);
        // The first copy of a duplicate wins.
        assert!(t.custom[0].enabled);
        assert!(valid_custom_id("c-saint-jean") && !valid_custom_id("christmas") && !valid_custom_id("c-é"));
    }

    #[test]
    fn at_most_fifty_custom_themes() {
        let list: Vec<Value> = (0..60).map(|i| custom(&format!("c-{i}"), true)).collect();
        let t = Themes::from_value(&json!({ "custom": list }));
        assert_eq!(t.custom.len(), MAX_CUSTOM);
        assert_eq!(t.custom[49].id, "c-49");
        assert_eq!(t.order.len(), 7 + MAX_CUSTOM);
    }

    #[test]
    fn custom_fields_clamped_or_defaulted() {
        let t = Themes::from_value(&json!({ "custom": [
            { "id": "c-a", "name": "  Saint-Jean  ", "enabled": true, "accent": "#2F6FDB", "tint": "#0b2a66", "tintStrength": 0.35 },
            { "id": "c-b", "name": "x".repeat(60), "enabled": "yes", "accent": "blue", "tint": "#12345", "tintStrength": 7, "layers": "none" },
            { "id": "c-c", "name": "   ", "tintStrength": -1 },
            { "id": "c-d", "name": 42, "tintStrength": "0.5", "accent": "#gggggg" }
        ] }));
        let [a, b, c, d] = [&t.custom[0], &t.custom[1], &t.custom[2], &t.custom[3]];
        assert_eq!((a.name.as_str(), a.enabled, a.accent, a.tint, a.tint_strength), ("Saint-Jean", true, Some([0x2f, 0x6f, 0xdb]), Some([0x0b, 0x2a, 0x66]), 0.35));
        assert_eq!((b.name.chars().count(), b.enabled, b.accent, b.tint, b.tint_strength), (40, false, None, None, 1.0));
        assert!(b.layers.is_empty());
        assert_eq!((c.name.as_str(), c.tint_strength, c.enabled), ("c-c", 0.0, false));
        assert_eq!((d.name.as_str(), d.tint_strength, d.accent), ("c-d", 0.3, None));
    }

    #[test]
    fn particle_layer_clamping() {
        let p = particles(json!({ "type": "particles", "kind": "confetti", "colors": ["#2f6fdb", "#ffffff"], "count": 120, "size": [6, 12],
            "speed": 1.0, "wind": 0.2, "direction": "down", "spin": true, "sway": 0.5, "opacity": 0.9 })).unwrap();
        assert_eq!(p, Particles { kind: Kind::Confetti, image: None, emoji: None, colors: vec![[0x2f, 0x6f, 0xdb], [255, 255, 255]], count: 120, size: [6.0, 12.0], speed: 1.0, wind: 0.2, direction: Direction::Down, spin: true, sway: 0.5, opacity: 0.9 });
        let p = particles(json!({ "type": "particles", "kind": "snow", "colors": ["#111111", "bad", "#222222", "#333333", "#444444", "#555555", "#666666", "#777777"],
            "count": 1000, "size": [200, 0], "speed": 9, "wind": -4, "direction": "sideways", "spin": "yes", "sway": 3, "opacity": 0 })).unwrap();
        assert_eq!(p.colors.len(), 6);
        assert_eq!(p.colors[1], [0x22, 0x22, 0x22]);
        assert_eq!((p.count, p.size, p.speed, p.wind, p.direction, p.spin, p.sway, p.opacity), (300, [2.0, 96.0], 3.0, -1.0, Direction::Down, false, 1.0, 0.05));
        // Missing fields -> defaults; count rounded; size min > max swapped; garbage size -> default.
        let p = particles(json!({ "type": "particles", "kind": "bats", "count": 12.6, "size": [40, 20], "direction": "float" })).unwrap();
        assert_eq!((p.count, p.size, p.speed, p.wind, p.direction, p.spin, p.sway, p.opacity, p.colors.len()), (13, [20.0, 40.0], 1.0, 0.0, Direction::Float, false, 0.3, 1.0, 0));
        let p = particles(json!({ "type": "particles", "kind": "stars", "count": -5, "size": [1, "x"] })).unwrap();
        assert_eq!((p.count, p.size), (0, [6.0, 12.0]));
        let p = particles(json!({ "type": "particles", "kind": "stars", "size": 30 })).unwrap();
        assert_eq!((p.size, p.count), ([6.0, 12.0], 80));
        for d in ["down", "up", "left", "right", "float"] {
            assert_eq!(particles(json!({ "type": "particles", "kind": "embers", "direction": d })).unwrap().direction.key(), d);
        }
        for k in ["snow", "petals", "leaves", "confetti", "eggs", "stars", "sparkles", "fireflies", "bats", "embers"] {
            assert_eq!(particles(json!({ "type": "particles", "kind": k })).unwrap().kind.key(), k);
        }
    }

    #[test]
    fn image_layers_need_a_valid_path() {
        let ok = |path: &str| particles(json!({ "type": "particles", "kind": "image", "image": path })).map(|p| p.image);
        for ext in ["png", "webp", "jpg"] {
            let path = format!("theme-assets/{HASH}.{ext}");
            assert_eq!(ok(&path), Some(Some(path.clone())));
        }
        for bad in [
            format!("theme-assets/{HASH}.jpeg"), format!("theme-assets/{HASH}.PNG"), format!("theme-assets/{}.png", HASH.to_uppercase()),
            format!("theme-assets/{}.png", &HASH[1..]), format!("theme-assets/{HASH}0.png"), format!("/theme-assets/{HASH}.png"),
            format!("files/{HASH}.png"), format!("theme-assets/{HASH}.png.png"), format!("theme-assets/../{HASH}.png"),
            format!("theme-assets/{HASH}.png?x"), format!("theme-assets/{}g.png", &HASH[1..]), String::new(),
        ] {
            assert_eq!(ok(&bad), None, "{bad}");
        }
        assert!(particles(json!({ "type": "particles", "kind": "image" })).is_none());
        assert!(particles(json!({ "type": "particles", "kind": "image", "image": 3 })).is_none());
        // `emoji` kept on image layers only, at most 8 chars.
        let with = |kind: &str, emoji: Value| particles(json!({ "type": "particles", "kind": kind, "image": format!("theme-assets/{HASH}.png"), "emoji": emoji })).unwrap().emoji;
        assert_eq!(with("image", json!("🎃")), Some("🎃".into()));
        assert_eq!(with("image", json!("123456789")), None);
        assert_eq!(with("image", json!(5)), None);
        assert_eq!(with("snow", json!("🎃")), None);
        // A non-image kind ignores `image`.
        assert_eq!(particles(json!({ "type": "particles", "kind": "snow", "image": "x" })).unwrap().image, None);
    }

    #[test]
    fn overlay_layers_and_unknowns() {
        let got = layers(json!([
            { "type": "garland", "colors": ["#2f6fdb", "#ffffff"] },
            { "type": "fog", "color": "#2f6fdb", "opacity": 0.4 },
            { "type": "glow", "corner": "top-left", "color": "#ffd27a", "rays": true },
            { "type": "moon" },
            { "type": "aurora", "colors": ["#3ddc84", "#7cc4ff"] },
            { "type": "rain" }, { "type": "particles", "kind": "rain" }, { "type": "particles" }, "fog", { "kind": "snow" },
            { "type": "glow", "corner": "bottom", "color": "nope", "rays": 1 },
            { "type": "fog", "opacity": 3 },
            { "type": "garland" }
        ]));
        assert_eq!(got, vec![
            Layer::Garland { colors: vec![[0x2f, 0x6f, 0xdb], [255, 255, 255]] },
            Layer::Fog { color: [0x2f, 0x6f, 0xdb], opacity: 0.4 },
            Layer::Glow { corner: Corner::TopLeft, color: [0xff, 0xd2, 0x7a], rays: true },
            Layer::Moon,
            Layer::Aurora { colors: vec![[0x3d, 0xdc, 0x84], [0x7c, 0xc4, 0xff]] },
            Layer::Glow { corner: Corner::TopRight, color: DEFAULT_GLOW, rays: false },
            Layer::Fog { color: [255, 255, 255], opacity: 1.0 },
            Layer::Garland { colors: vec![] },
        ]);
    }

    #[test]
    fn at_most_eight_layers_after_dropping_invalid_ones() {
        let mut list = vec![json!({ "type": "bogus" }); 3];
        list.extend((0..10).map(|_| json!({ "type": "moon" })));
        assert_eq!(layers(Value::Array(list)).len(), MAX_LAYERS);
    }

    #[test]
    fn active_theme_follows_order() {
        let t = Themes::from_value(&json!({ "winter": true, "christmas": true }));
        assert_eq!(t.active(), Some(Active::Builtin(Theme::Christmas)));
        let t = Themes::from_value(&json!({ "winter": true, "christmas": true, "order": ["winter"] }));
        assert_eq!(t.active(), Some(Active::Builtin(Theme::Winter)));
        // A custom theme first in the order wins only while enabled.
        let t = Themes::from_value(&json!({ "winter": true, "order": ["c-off", "c-on", "winter"], "custom": [custom("c-off", false), custom("c-on", true)] }));
        assert_eq!(t.active().map(|a| a.key().to_string()), Some("c-on".into()));
        let t = Themes::from_value(&json!({ "winter": true, "order": ["winter", "c-on"], "custom": [custom("c-on", true)] }));
        assert_eq!(t.active(), Some(Active::Builtin(Theme::Winter)));
        // A custom theme missing from the order comes after all built-ins.
        let t = Themes::from_value(&json!({ "winter": false, "custom": [custom("c-on", true)] }));
        assert_eq!(t.active().map(|a| a.key().to_string()), Some("c-on".into()));
        // Nothing on: base look.
        let t = Themes::from_value(&json!({ "winter": false, "custom": [custom("c-off", false)] }));
        assert_eq!(t.active(), None);
    }

    #[test]
    fn effects_switch_and_legacy_migration() {
        let t = Themes::default();
        assert_eq!(t.shown(&json!({})), Some(Active::Builtin(Theme::Winter)));
        assert_eq!(t.shown(&json!({ "themeEffects": true })), Some(Active::Builtin(Theme::Winter)));
        assert_eq!(t.shown(&json!({ "themeEffects": false })), None);
        assert_eq!(t.shown(&json!({ "themeEffects": "no" })), Some(Active::Builtin(Theme::Winter)));
        // specialTheme is no longer read.
        assert_eq!(t.shown(&json!({ "specialTheme": "none" })), Some(Active::Builtin(Theme::Winter)));
        let map = |v: Value| v.as_object().cloned().unwrap_or_default();
        assert!(legacy_effects_off(&map(json!({ "specialTheme": "none" }))));
        assert!(legacy_effects_off(&map(json!({ "winter": { "style": "base" } }))));
        assert!(legacy_effects_off(&map(json!({ "specialTheme": "auto", "winter": { "style": "base" } }))));
        assert!(!legacy_effects_off(&map(json!({ "specialTheme": "none", "themeEffects": true }))));
        assert!(!legacy_effects_off(&map(json!({ "winter": { "style": "base" }, "themeEffects": true }))));
        assert!(!legacy_effects_off(&map(json!({}))));
        assert!(!legacy_effects_off(&map(json!({ "specialTheme": "christmas", "winter": { "style": "winter" } }))));
        assert!(!legacy_effects_off(&map(json!({ "winter": { "style": "classic" } }))));
    }

    #[test]
    fn round_trip_through_serde() {
        let source = json!({
            "winter": true, "christmas": false, "easter": false, "spring": false, "summer": false, "fall": false, "halloween": false,
            "order": ["halloween", "christmas", "c-saint-jean", "easter", "winter", "fall", "summer", "spring"],
            "custom": [{ "id": "c-saint-jean", "name": "Saint-Jean", "enabled": true, "accent": "#2f6fdb", "tint": "#0b2a66", "tintStrength": 0.35,
                "layers": [
                    { "type": "particles", "kind": "confetti", "colors": ["#2f6fdb", "#ffffff"], "count": 120, "size": [6, 12], "speed": 1.0, "wind": 0.2, "direction": "down", "spin": true, "sway": 0.5, "opacity": 0.9 },
                    { "type": "particles", "kind": "image", "image": format!("theme-assets/{HASH}.png"), "emoji": "⚜️", "count": 25, "size": [24, 40], "speed": 0.8, "wind": 0, "direction": "down", "spin": false, "sway": 0.3, "opacity": 1 },
                    { "type": "garland", "colors": ["#2f6fdb", "#ffffff"] }, { "type": "fog", "color": "#2f6fdb", "opacity": 0.4 },
                    { "type": "glow", "corner": "top-right", "color": "#ffd27a", "rays": true }, { "type": "moon" }, { "type": "aurora", "colors": ["#3ddc84", "#7cc4ff"] }
                ] }]
        });
        let parsed: Themes = serde_json::from_value(source).unwrap();
        assert_eq!(parsed.custom[0].layers.len(), 7);
        assert_eq!(parsed.active().map(|a| a.key().to_string()), Some("c-saint-jean".into()));
        let back: Themes = serde_json::from_value(serde_json::to_value(&parsed).unwrap()).unwrap();
        assert_eq!(back, parsed);
    }
}

/// Cross-check with the admin site and the Electron launcher (same inputs, same sanitized output):
/// ATM_XCHECK_IN=<JSON array of pack.themes values> ATM_XCHECK_OUT=<file> cargo test xcheck -- --ignored
#[cfg(test)]
mod xcheck {
    #[test]
    #[ignore]
    fn xcheck() {
        let (Ok(input), Ok(output)) = (std::env::var("ATM_XCHECK_IN"), std::env::var("ATM_XCHECK_OUT")) else { return };
        let cases: Vec<serde_json::Value> = serde_json::from_str(&std::fs::read_to_string(input).unwrap()).unwrap();
        let out: Vec<serde_json::Value> = cases.iter().map(|v| super::Themes::from_value(v).to_value()).collect();
        std::fs::write(output, serde_json::to_string(&out).unwrap()).unwrap();
    }
}
