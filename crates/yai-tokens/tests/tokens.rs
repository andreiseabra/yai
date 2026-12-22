use std::path::PathBuf;

use yai_tokens::{Theme, contrast, generate, legible_256, load, nearest_256, xterm_rgb};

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

#[test]
fn every_text_colour_reads_on_its_background() {
    let tokens = load(&root().join("design-system/tokens")).expect("tokens");
    for Theme { name, roles } in &tokens.themes {
        let of = |role: &str| roles.iter().find(|r| r.name == role).expect(role).rgb;
        for role in roles.iter().filter(|r| r.name != "bg.base") {
            let ratio = contrast(role.rgb, of("bg.base"));
            assert!(ratio >= 4.5, "{name} {}: {ratio:.2}", role.name);
            if role.ansi.is_some() {
                let close = xterm_rgb(legible_256(role.rgb, of("bg.base")));
                let ratio = contrast(close, of("bg.base"));
                assert!(ratio >= 4.5, "{name} {} in 256: {ratio:.2}", role.name);
            }
        }
    }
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
