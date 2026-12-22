use std::path::PathBuf;

use yai_tokens::{
    STYLESHEET, Theme, contrast, generate, legible_256, load, nearest_256, stylesheet, xterm_rgb,
};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[test]
fn the_generated_palette_is_up_to_date() {
    let tokens = load(&root().join("design-system/tokens")).expect("tokens");
    let committed = std::fs::read_to_string(root().join(yai_tokens::PALETTE)).expect("palette");
    assert_eq!(
        committed.replace("\r\n", "\n"),
        generate(&tokens),
        "run `cargo xtask tokens`"
    );
}

/// Text roles, the surfaces they are drawn on, and the minimum ratio.
const TEXT: [&str; 6] = [
    "text.default",
    "text.muted",
    "text.subtle",
    "accent.text",
    "status.success",
    "status.danger",
];
const SURFACES: [&str; 4] = ["bg.base", "bg.surface", "bg.raised", "bg.hover"];

#[test]
fn every_text_colour_reads_on_its_background() {
    let tokens = load(&root().join("design-system/tokens")).expect("tokens");
    for Theme { name, roles } in &tokens.themes {
        let of = |role: &str| roles.iter().find(|r| r.name == role).expect(role).rgb;
        for text in TEXT {
            for surface in SURFACES {
                let ratio = contrast(of(text), of(surface));
                assert!(ratio >= 4.5, "{name} {text} on {surface}: {ratio:.2}");
            }
        }
        for fill in ["accent.default", "accent.hover"] {
            let ratio = contrast(of("text.on-accent"), of(fill));
            assert!(ratio >= 4.5, "{name} on {fill}: {ratio:.2}");
        }
        // Not text: the focus ring needs 3:1 (WCAG 1.4.11).
        for surface in SURFACES {
            let ratio = contrast(of("border.focus"), of(surface));
            assert!(ratio >= 3.0, "{name} focus on {surface}: {ratio:.2}");
        }
        for role in roles.iter().filter(|r| r.ansi.is_some()) {
            let close = xterm_rgb(legible_256(role.rgb, of("bg.base")));
            let ratio = contrast(close, of("bg.base"));
            assert!(ratio >= 4.5, "{name} {} in 256: {ratio:.2}", role.name);
        }
    }
}

#[test]
fn the_app_stylesheet_is_up_to_date_and_has_both_themes() {
    let dir = root().join("design-system/tokens");
    let css = stylesheet(&dir).expect("css");
    for wanted in [
        ":root,\n[data-theme=\"dark\"] {",
        "[data-theme=\"light\"] {",
        "--color-bg-base: #",
        "--space-4: 16px;",
        "--radius-lg: 12px;",
        "--font-family-serif: \"Newsreader\", ",
        "--font-weight-medium: 500;",
        "--size-sidebar: 240px;",
    ] {
        assert!(css.contains(wanted), "{wanted}");
    }
    let committed = std::fs::read_to_string(root().join(STYLESHEET)).expect("tokens.css");
    assert_eq!(
        committed.replace("\r\n", "\n"),
        css,
        "run `cargo xtask tokens`"
    );
}

#[test]
fn colours_convert_and_approximate() {
    let tokens = load(&root().join("design-system/tokens")).expect("tokens");
    let dark = tokens
        .themes
        .iter()
        .find(|t| t.name == "dark")
        .expect("dark");
    let base = dark.roles.iter().find(|r| r.name == "bg.base").expect("bg");
    // The hex the palette document gives for neutral.950, within rounding.
    for (got, want) in base.rgb.into_iter().zip([0x0d_u8, 0x0a, 0x06]) {
        assert!(got.abs_diff(want) <= 2, "{:?}", base.rgb);
    }
    assert_eq!(nearest_256([0, 0, 0]), 16);
    assert_eq!(nearest_256([255, 255, 255]), 231);
    assert_eq!(nearest_256([255, 0, 0]), 196);
    assert_eq!(nearest_256([128, 128, 128]), 244);
}

#[test]
fn broken_tokens_are_refused() {
    let dir = std::env::temp_dir().join(format!("yai-tokens-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    assert!(load(&dir).is_err());
}

#[test]
fn the_app_styles_use_only_tokens() {
    let path = root().join("packages/ui/src/app.css");
    let css = std::fs::read_to_string(path).expect("app.css");
    for (number, line) in css.lines().enumerate() {
        // A hex colour, a colour function or a length written by hand.
        let literal = line.contains(": #")
            || line.contains("rgb(")
            || line.contains("oklch(")
            || line
                .match_indices("px")
                .any(|(at, _)| line[..at].ends_with(|c: char| c.is_ascii_digit()));
        assert!(!literal, "app.css:{}: {line}", number + 1);
    }
}

#[test]
fn the_fonts_are_local_and_carry_their_license() {
    let dir = root().join("packages/ui/src");
    let css = std::fs::read_to_string(dir.join("fonts.css")).expect("fonts.css");
    assert!(!css.contains("http"), "no font may come from the network");
    let files: Vec<&str> = css
        .split("url(\"")
        .skip(1)
        .filter_map(|rest| rest.split('"').next())
        .collect();
    assert_eq!(files.len(), 3);
    for file in files {
        let path = dir.join(file);
        let bytes = std::fs::read(&path).expect(file);
        assert!(bytes.starts_with(b"wOF2"), "{file}");
        let license = path.parent().expect("folder").join("OFL.txt");
        let text = std::fs::read_to_string(license).expect("OFL.txt");
        assert!(text.contains("SIL OPEN FONT LICENSE"), "{file}");
    }
}
