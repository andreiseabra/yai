//! Design tokens (DTCG 2025.10) to the TUI's palette
//! (`docs/plano/13-design-system.md` §5.1–§5.2) and to the app's stylesheet.
//! The TypeScript output comes with the app.

use std::fs;
use std::path::Path;

use serde_json::Value;

/// Where the generated file lives, from the repository's root.
pub const PALETTE: &str = "crates/yai-cli/src/tui/palette.rs";

/// The variables the app and the catalogue are styled with.
pub const STYLESHEET: &str = "packages/ui/src/tokens.css";

/// Primitive files whose tokens do not change with the theme.
const SCALES: [&str; 2] = ["dimensao", "tipografia"];

const THEMES: [(&str, &str); 2] = [("light", "claro"), ("dark", "escuro")];
const ANSI: [&str; 16] = [
    "black",
    "red",
    "green",
    "yellow",
    "blue",
    "magenta",
    "cyan",
    "white",
    "bright-black",
    "bright-red",
    "bright-green",
    "bright-yellow",
    "bright-blue",
    "bright-magenta",
    "bright-cyan",
    "bright-white",
];

#[derive(Debug, thiserror::Error)]
pub enum TokenError {
    #[error("{0}: {1}")]
    File(String, String),
    #[error("token {0}: {1}")]
    Token(String, &'static str),
}

#[derive(Debug)]
pub struct Role {
    pub name: String,
    pub rgb: [u8; 3],
    /// Index in the terminal's own 16 colours; the background has none.
    pub ansi: Option<u8>,
}

#[derive(Debug)]
pub struct Theme {
    pub name: &'static str,
    pub roles: Vec<Role>,
}

#[derive(Debug)]
pub struct Tokens {
    pub themes: Vec<Theme>,
}

fn read(path: &Path) -> Result<Value, TokenError> {
    let failed = |e: String| TokenError::File(path.display().to_string(), e);
    let text = fs::read_to_string(path).map_err(|e| failed(e.to_string()))?;
    serde_json::from_str(&text).map_err(|e| failed(e.to_string()))
}

/// Every token under `node`, as dotted path and `$value`.
fn flatten<'a>(node: &'a Value, path: &str, out: &mut Vec<(String, &'a Value)>) {
    if let Some(value) = node.get("$value") {
        out.push((path.to_owned(), value));
        return;
    }
    for (key, child) in node.as_object().into_iter().flatten() {
        if !key.starts_with('$') {
            let path = match path {
                "" => key.clone(),
                _ => format!("{path}.{key}"),
            };
            flatten(child, &path, out);
        }
    }
}

fn linear_to_srgb(x: f64) -> u8 {
    let x = x.clamp(0.0, 1.0);
    let gamma = if x <= 0.003_130_8 {
        12.92 * x
    } else {
        1.055 * x.powf(1.0 / 2.4) - 0.055
    };
    // In range by the clamp above.
    (gamma * 255.0).round() as u8
}

fn srgb_to_linear(x: u8) -> f64 {
    let x = f64::from(x) / 255.0;
    if x <= 0.040_45 {
        x / 12.92
    } else {
        ((x + 0.055) / 1.055).powf(2.4)
    }
}

fn oklch_to_rgb([l, c, h]: [f64; 3]) -> [u8; 3] {
    let (a, b) = (c * h.to_radians().cos(), c * h.to_radians().sin());
    let l_ = (l + 0.396_337_777_4 * a + 0.215_803_757_3 * b).powi(3);
    let m = (l - 0.105_561_345_8 * a - 0.063_854_172_8 * b).powi(3);
    let s = (l - 0.089_484_177_5 * a - 1.291_485_548 * b).powi(3);
    [
        linear_to_srgb(4.076_741_662_1 * l_ - 3.307_711_591_3 * m + 0.230_969_929_2 * s),
        linear_to_srgb(-1.268_438_004_6 * l_ + 2.609_757_401_1 * m - 0.341_319_396_5 * s),
        linear_to_srgb(-0.004_196_086_3 * l_ - 0.703_418_614_7 * m + 1.707_614_701 * s),
    ]
}

fn oklab([r, g, b]: [u8; 3]) -> [f64; 3] {
    let (r, g, b) = (srgb_to_linear(r), srgb_to_linear(g), srgb_to_linear(b));
    let l = (0.412_221_470_8 * r + 0.536_332_536_3 * g + 0.051_445_992_9 * b).cbrt();
    let m = (0.211_903_498_2 * r + 0.680_699_545_1 * g + 0.107_396_956_6 * b).cbrt();
    let s = (0.088_302_461_9 * r + 0.281_718_837_6 * g + 0.629_978_700_5 * b).cbrt();
    [
        0.210_454_255_3 * l + 0.793_617_785 * m - 0.004_072_046_8 * s,
        1.977_998_495_1 * l - 2.428_592_205 * m + 0.450_593_709_9 * s,
        0.025_904_037_1 * l + 0.782_771_766_2 * m - 0.808_675_766 * s,
    ]
}

/// The colour of a fixed xterm-256 index (16–255).
pub fn xterm_rgb(index: u8) -> [u8; 3] {
    const STEPS: [u8; 6] = [0, 95, 135, 175, 215, 255];
    if index >= 232 {
        return [8 + 10 * (index - 232); 3];
    }
    let i = index.saturating_sub(16);
    let step = |n: u8| STEPS[usize::from(n)];
    [step(i / 36), step(i / 6 % 6), step(i % 6)]
}

/// The closest of the xterm-256 colours that no terminal theme changes (16–255).
pub fn nearest_256(rgb: [u8; 3]) -> u8 {
    closest(rgb, |_| true)
}

fn closest(rgb: [u8; 3], accept: impl Fn([u8; 3]) -> bool) -> u8 {
    let target = oklab(rgb);
    let distance = |index| -> f64 {
        oklab(xterm_rgb(index))
            .iter()
            .zip(target)
            .map(|(a, b)| (a - b).powi(2))
            .sum()
    };
    (16..=255)
        .filter(|&index| accept(xterm_rgb(index)))
        .min_by(|&a, &b| distance(a).total_cmp(&distance(b)))
        .unwrap_or(16)
}

/// WCAG 2.x contrast ratio.
pub fn contrast(a: [u8; 3], b: [u8; 3]) -> f64 {
    let luminance = |[r, g, b]: [u8; 3]| {
        0.2126 * srgb_to_linear(r) + 0.7152 * srgb_to_linear(g) + 0.0722 * srgb_to_linear(b)
    };
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

fn components(value: &Value) -> Option<[f64; 3]> {
    if value.get("colorSpace")?.as_str()? != "oklch" {
        return None;
    }
    let list = value.get("components")?.as_array()?;
    match list.as_slice() {
        [l, c, h] => Some([l.as_f64()?, c.as_f64()?, h.as_f64()?]),
        _ => None,
    }
}

/// Reads `primitivos/`, the two semantic themes and `terminal.tokens.json`.
pub fn load(dir: &Path) -> Result<Tokens, TokenError> {
    let primitives = read(&dir.join("primitivos/cor.tokens.json"))?;
    let mut all = Vec::new();
    flatten(&primitives, "", &mut all);
    let terminal = read(&dir.join("terminal.tokens.json"))?;
    let mut ansi = Vec::new();
    flatten(&terminal, "", &mut ansi);

    let mut themes = Vec::new();
    for (name, file) in THEMES {
        let semantic = read(&dir.join(format!("semantico/{file}.tokens.json")))?;
        let mut tokens = Vec::new();
        flatten(&semantic, "", &mut tokens);
        let mut roles = Vec::new();
        for (path, value) in tokens {
            let fail = |why| TokenError::Token(path.clone(), why);
            let target = value
                .as_str()
                .and_then(|v| v.strip_prefix('{')?.strip_suffix('}'))
                .ok_or_else(|| fail("must reference a primitive"))?;
            let primitive = all
                .iter()
                .find(|(p, _)| p == target)
                .ok_or_else(|| fail("references a token that does not exist"))?;
            let color = components(primitive.1).ok_or_else(|| fail("is not an oklch colour"))?;
            let ansi = match ansi.iter().find(|(p, _)| *p == path) {
                None => None,
                Some((_, value)) => Some(
                    value
                        .as_str()
                        .and_then(|v| ANSI.iter().position(|a| *a == v))
                        .and_then(|i| u8::try_from(i).ok())
                        .ok_or_else(|| fail("has no such ANSI colour"))?,
                ),
            };
            roles.push(Role {
                name: path.trim_start_matches("color.").to_owned(),
                rgb: oklch_to_rgb(color),
                ansi,
            });
        }
        roles.sort_by(|a, b| a.name.cmp(&b.name));
        themes.push(Theme { name, roles });
    }
    Ok(Tokens { themes })
}

/// One scale token as a CSS value.
fn css_value(value: &Value) -> Option<String> {
    if let Some(number) = value.as_u64() {
        return Some(number.to_string());
    }
    if let Some(families) = value.as_array() {
        let quoted: Option<Vec<String>> = families
            .iter()
            .map(|f| {
                let name = f.as_str()?;
                // Generic families are keywords and lose their meaning quoted.
                let generic = [
                    "serif",
                    "sans-serif",
                    "monospace",
                    "system-ui",
                    "ui-monospace",
                ];
                Some(if generic.contains(&name) {
                    name.to_owned()
                } else {
                    format!("\"{name}\"")
                })
            })
            .collect();
        return Some(quoted?.join(", "));
    }
    let unit = value.get("unit")?.as_str()?;
    Some(format!("{}{unit}", value.get("value")?.as_u64()?))
}

/// The CSS variables of every theme. Dark is the default; light follows the
/// system unless `data-theme` says otherwise.
pub fn stylesheet(dir: &Path) -> Result<String, TokenError> {
    let mut scales = String::new();
    for file in SCALES {
        let json = read(&dir.join(format!("primitivos/{file}.tokens.json")))?;
        let mut tokens = Vec::new();
        flatten(&json, "", &mut tokens);
        // The key order of a parsed object depends on the features built with it.
        tokens.sort_by(|a, b| a.0.cmp(&b.0));
        for (path, value) in tokens {
            let value = css_value(value)
                .ok_or_else(|| TokenError::Token(path.clone(), "has no CSS form"))?;
            scales.push_str(&format!("  --{}: {value};\n", path.replace('.', "-")));
        }
    }
    let loaded = load(dir)?;
    let colours = |name: &str, indent: &str| -> String {
        loaded
            .themes
            .iter()
            .filter(|t| t.name == name)
            .flat_map(|t| &t.roles)
            .map(|role| {
                let [r, g, b] = role.rgb;
                let name = role.name.replace('.', "-");
                format!("{indent}--color-{name}: #{r:02x}{g:02x}{b:02x};\n")
            })
            .collect()
    };
    Ok(format!(
        "/* Generated by `cargo xtask tokens` from `design-system/tokens`. Do not edit. */\n\n\
         :root {{\n{scales}}}\n\n\
         :root,\n[data-theme=\"dark\"] {{\n  color-scheme: dark;\n{}}}\n\n\
         [data-theme=\"light\"] {{\n  color-scheme: light;\n{}}}\n\n\
         @media (prefers-color-scheme: light) {{\n  :root:not([data-theme]) {{\n    color-scheme: light;\n{}  }}\n}}\n",
        colours("dark", "  "),
        colours("light", "  "),
        colours("light", "    "),
    ))
}

/// The 256-colour index used for a role over its theme's background.
pub fn legible_256(rgb: [u8; 3], background: [u8; 3]) -> u8 {
    closest(rgb, |c| contrast(c, background) >= 4.5)
}

/// The Rust source of the palette, already in rustfmt's style.
pub fn generate(tokens: &Tokens) -> String {
    let mut out = String::from(
        "//! Generated by `cargo xtask tokens` from `design-system/tokens`. Do not edit.\n\n\
         /// A colour at each level of terminal support.\n\
         #[derive(Debug, Clone, Copy)]\n\
         pub struct Shade {\n    pub rgb: (u8, u8, u8),\n    pub x256: u8,\n    pub ansi: u8,\n}\n",
    );
    // The roles the TUI draws text with: those that have a 16-colour mapping.
    let names: Vec<&str> = tokens
        .themes
        .first()
        .into_iter()
        .flat_map(|t| &t.roles)
        .filter(|r| r.ansi.is_some())
        .map(|r| r.name.as_str())
        .collect();
    out.push_str("\n#[derive(Debug, Clone, Copy)]\npub struct Palette {\n");
    for name in &names {
        out.push_str(&format!("    pub {}: Shade,\n", name.replace('.', "_")));
    }
    out.push_str("}\n");
    for theme in &tokens.themes {
        let background = theme.roles.iter().find(|r| r.name == "bg.base");
        out.push_str(&format!(
            "\npub const {}: Palette = Palette {{\n",
            theme.name.to_uppercase()
        ));
        for role in &theme.roles {
            let Some(ansi) = role.ansi else { continue };
            let [r, g, b] = role.rgb;
            out.push_str(&format!(
                "    {}: Shade {{\n        rgb: ({r}, {g}, {b}),\n        x256: {},\n        ansi: {ansi},\n    }},\n",
                role.name.replace('.', "_"),
                // Rounding to 256 colours must not cost the legibility.
                background.map_or_else(
                    || nearest_256(role.rgb),
                    |bg| legible_256(role.rgb, bg.rgb),
                ),
            ));
        }
        out.push_str("};\n");
    }
    out
}
