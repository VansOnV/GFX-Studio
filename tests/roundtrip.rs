use gfx_studio::Movie;

/// Header, a sprite holding a long-form short tag, an unknown tag and End.
fn sample(signature: &[u8; 3]) -> Vec<u8> {
    let mut f = signature.to_vec();
    f.extend([8, 0, 0, 0, 0, 0x00, 0, 30, 1, 0]);
    let sprite: &[u8] = &[1, 0, 1, 0, 0x7f, 0x00, 1, 0, 0, 0, 0xaa, 0, 0];
    f.extend(((39u16 << 6) | sprite.len() as u16).to_le_bytes());
    f.extend(sprite);
    f.extend(((999u16 << 6) | 2).to_le_bytes());
    f.extend([1, 2, 0, 0]);
    f
}

#[test]
fn keeps_every_byte() {
    let file = sample(b"GFX");
    assert_eq!(Movie::open(&file).unwrap().save(), file);
}

#[test]
fn rejects_damage_without_panicking() {
    let file = sample(b"GFX");
    for n in 0..file.len() {
        let _ = Movie::open(&file[..n]);
    }
    assert!(Movie::open(b"not a movie").is_err());
}

/// A GFX with one empty DefineShape3, id 1.
fn with_shape() -> Movie {
    let mut f = b"GFX".to_vec();
    f.extend([8, 0, 0, 0, 0, 0x00, 0, 30, 1, 0]);
    let body: &[u8] = &[1, 0, 0x00, 0, 0, 0x00, 0];
    f.extend(((32u16 << 6) | body.len() as u16).to_le_bytes());
    f.extend(body);
    f.extend([0, 0]);
    Movie::open(&f).unwrap()
}

#[test]
fn svg_survives_import_and_export() {
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="20" viewBox="-10 -10 20 20">
<path fill="#ff0000" d="M-10 -10L10 -10L10 10Z"/>
<path fill="none" stroke="#000000" stroke-width="2" d="M0 0L5 5"/></svg>"##;
    let mut movie = with_shape();
    movie.replace_shape(1, svg, true).unwrap();
    let out = movie.shape_svg(1).unwrap();
    assert!(out.contains(r##"fill="#ff0000""##), "{out}");
    assert!(out.contains("M-10 -10L10 -10L10 10L-10 -10Z"), "{out}");
    assert!(out.contains(r#"stroke-width="2""#), "{out}");
    let saved = movie.save();
    assert_eq!(Movie::open(&saved).unwrap().declared_len as usize, saved.len());
}

#[test]
fn refuses_what_it_cannot_draw() {
    let mut movie = with_shape();
    let text = r#"<svg xmlns="http://www.w3.org/2000/svg" width="9" height="9"><text>a</text></svg>"#;
    assert!(movie.replace_shape(1, text, false).is_err());
    assert!(movie.replace_shape(2, text, false).is_err());
}

#[test]
fn pcode_round_trips_blocks_jumps_and_values() {
    use gfx_studio::pcode::{assemble, disassemble};
    let source = r#"ConstantPool "a", "b\n"
loc_0:
Push "b\n", $"a", "lit", 1.5f, 1f, -3, 2.25, 4.0, true, null, undefined, register2
DefineFunction2 "f", 1, 42, false, false, false, false, false, true, false, true, false, 1, "x" {
  Push "a"
  If loc_end
  Return
  loc_end:
}
DefineFunction "g", 2, "p", "q" {
}
Try "e" {
  Trace
}
Catch {
  Pop
}
Finally {
}
Try register3 {
}
Catch {
}
Try {
  Trace
}
Finally {
  Pop
}
GetURL2 true, false, 2
GotoFrame2 true, true, 7
GotoFrame2 false, true
GoToLabel "x"
Jump loc_0
"#;
    let code = assemble(source).unwrap();
    let text = disassemble(&code).unwrap();
    assert_eq!(assemble(&text).unwrap(), code, "{text}");
    // FFDec's spelling comes back out exactly.
    for want in [
        "Push \"b\\n\", $\"a\", \"lit\", 1.5f, 1f, -3, 2.25, 4.0, true, null, undefined, register2",
        "DefineFunction2 \"f\", 1, 42, false, false, false, false, false, true, false, true, false, 1, \"x\" {",
        "DefineFunction \"g\", 2, \"p\", \"q\" {",
        "Try \"e\" {",
        "Try register3 {",
        "Try {",
        "Catch {",
        "Finally {",
        "GetURL2 true, false, 2",
        "GotoFrame2 true, true, 7",
        "GoToLabel \"x\"",
    ] {
        assert!(text.lines().any(|l| l.trim() == want), "missing `{want}` in\n{text}");
    }
    assert!(assemble("Catch {\n}").is_err());
    assert!(assemble("Try \"e\" {\n}").is_err());
    assert!(assemble("Jump nowhere").is_err());
    for n in 0..code.len() {
        let _ = disassemble(&code[..n]);
    }
}

#[test]
fn editing_one_pixel_only_touches_its_block() {
    use gfx_studio::texture::{update, Image, Kind};
    for kind in [Kind::Dxt1, Kind::Dxt3, Kind::Dxt5, Kind::Bgra] {
        let old: Vec<u8> = (0..kind.level_size(16, 16)).map(|i| (i * 37 % 251) as u8).collect();
        let mut image: Image = kind.decode(&old, 16, 16);
        assert_eq!(update(kind, &old, &image, 1), old, "{kind:?}");
        image.pixels[0] = [255, 0, 0, 255];
        let new = update(kind, &old, &image, 1);
        let size = if kind == Kind::Bgra { 4 } else { kind.level_size(4, 4) };
        assert_eq!(new[size..], old[size..], "{kind:?}");
        let got = kind.decode(&new, 16, 16).pixels[0];
        assert!(got[0] > 230 && got[1] < 90 && got[3] > 230, "{kind:?} {got:?}");
    }
}
