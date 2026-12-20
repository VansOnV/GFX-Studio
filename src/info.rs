//! Names and ids of tags, for the user interface.
use crate::Tag;
use std::collections::HashMap;

pub fn tag_name(code: u16) -> &'static str {
    match code {
        0 => "End",
        1 => "ShowFrame",
        2 => "DefineShape",
        4 => "PlaceObject",
        5 => "RemoveObject",
        6 => "DefineBits",
        7 => "DefineButton",
        8 => "JPEGTables",
        9 => "SetBackgroundColor",
        10 => "DefineFont",
        11 => "DefineText",
        12 => "DoAction",
        13 => "DefineFontInfo",
        14 => "DefineSound",
        15 => "StartSound",
        17 => "DefineButtonSound",
        18 => "SoundStreamHead",
        19 => "SoundStreamBlock",
        20 => "DefineBitsLossless",
        21 => "DefineBitsJPEG2",
        22 => "DefineShape2",
        23 => "DefineButtonCxform",
        24 => "Protect",
        26 => "PlaceObject2",
        28 => "RemoveObject2",
        32 => "DefineShape3",
        33 => "DefineText2",
        34 => "DefineButton2",
        35 => "DefineBitsJPEG3",
        36 => "DefineBitsLossless2",
        37 => "DefineEditText",
        39 => "DefineSprite",
        41 => "ProductInfo",
        43 => "FrameLabel",
        45 => "SoundStreamHead2",
        46 => "DefineMorphShape",
        48 => "DefineFont2",
        3 => "FreeCharacter",
        25 => "PathsArePostScript",
        29 => "SyncFrame",
        31 => "FreeAll",
        38 => "DefineVideo",
        40 => "NameCharacter",
        42 => "DefineTextFormat",
        49 => "GenCommand",
        51 => "CharacterSet",
        52 => "FontRef",
        72 => "DoABC",
        85 => "PlaceImagePrivate",
        93 => "EnableTelemetry",
        94 => "PlaceObject4",
        56 => "ExportAssets",
        57 => "ImportAssets",
        58 => "EnableDebugger",
        59 => "DoInitAction",
        60 => "DefineVideoStream",
        61 => "VideoFrame",
        62 => "DefineFontInfo2",
        63 => "DebugID",
        64 => "EnableDebugger2",
        65 => "ScriptLimits",
        66 => "SetTabIndex",
        69 => "FileAttributes",
        70 => "PlaceObject3",
        71 => "ImportAssets2",
        73 => "DefineFontAlignZones",
        74 => "CSMSettings",
        75 => "DefineFont3",
        76 => "SymbolClass",
        77 => "Metadata",
        78 => "DefineScalingGrid",
        82 => "DoABC2",
        83 => "DefineShape4",
        84 => "DefineMorphShape2",
        86 => "DefineSceneAndFrameLabelData",
        87 => "DefineBinaryData",
        88 => "DefineFontName",
        89 => "StartSound2",
        90 => "DefineBitsJPEG4",
        91 => "DefineFont4",
        1000 => "ExporterInfo",
        1001 => "DefineExternalImage",
        1002 => "FontTextureInfo",
        1003 => "DefineExternalGradient",
        1004 => "DefineGradientMap",
        1005 => "DefineCompactedFont",
        1006 => "DefineExternalSound",
        1007 => "DefineExternalStreamSound",
        1008 => "DefineSubImage",
        1009 => "DefineExternalImage2",
        _ => "Unknown",
    }
}

pub fn u16_at(b: &[u8], p: usize) -> Option<u16> {
    Some(u16::from_le_bytes([*b.get(p)?, *b.get(p + 1)?]))
}

/// Length-prefixed string, returning the text and the position after it.
pub fn pstr(b: &[u8], p: usize) -> Option<(String, usize)> {
    let end = p + 1 + usize::from(*b.get(p)?);
    Some((String::from_utf8_lossy(b.get(p + 1..end)?).into_owned(), end))
}

pub fn exports(tags: &[Tag]) -> HashMap<u16, String> {
    let mut names = HashMap::new();
    for tag in tags.iter().filter(|t| t.code == 56) {
        let (b, mut p) = (&tag.body, 2);
        for _ in 0..u16_at(b, 0).unwrap_or(0) {
            let Some(id) = u16_at(b, p) else { break };
            let Some(rest) = b.get(p + 2..) else { break };
            let len = rest.iter().position(|&c| c == 0).unwrap_or(rest.len());
            names.insert(id, String::from_utf8_lossy(&rest[..len]).into_owned());
            p += 3 + len;
        }
    }
    names
}

pub fn character_id(tag: &Tag) -> Option<u16> {
    match tag.code {
        2 | 6 | 7 | 10 | 11 | 14 | 20 | 21 | 22 | 32 | 33 | 34 | 35 | 36 | 37 | 39 | 46 | 48 | 59 | 60 | 75 | 83 | 84 | 90 | 91 | 1001 | 1003 | 1005 | 1009 => u16_at(&tag.body, 0),
        _ => None,
    }
}

/// Name of the texture file an external image points to.
pub fn external_file(tag: &Tag) -> Option<String> {
    match tag.code {
        1009 => pstr(&tag.body, 10).and_then(|(_, p)| pstr(&tag.body, p)).map(|x| x.0),
        1003 => pstr(&tag.body, 6).map(|x| x.0),
        _ => None,
    }
}

/// One line of a tag's contents.
pub struct Field {
    pub name: String,
    pub value: String,
    /// The character this line points to, for "Jump to character".
    pub jump: Option<u16>,
}

/// The character a tag acts on, when it is not the one it defines.
pub fn target_id(tag: &Tag) -> Option<u16> {
    let b = &tag.body;
    match tag.code {
        4 => u16_at(b, 0),
        26 => (b.first()? & 2 != 0).then(|| u16_at(b, 3)).flatten(),
        70 => {
            let (flags, flags2) = (*b.first()?, *b.get(1)?);
            let mut p = 4;
            if flags2 & 8 != 0 || (flags2 & 16 != 0 && flags & 2 != 0) {
                p += b.get(p..)?.iter().position(|&c| c == 0)? + 1;
            }
            (flags & 2 != 0).then(|| u16_at(b, p)).flatten()
        }
        59 | 73 | 74 | 78 => u16_at(b, 0),
        _ => None,
    }
}

/// Depth of a placement or removal.
pub fn depth(tag: &Tag) -> Option<u16> {
    match tag.code {
        26 => u16_at(&tag.body, 1),
        70 => u16_at(&tag.body, 2),
        28 => u16_at(&tag.body, 0),
        _ => None,
    }
}

fn zstr(b: &[u8], p: usize) -> (String, usize) {
    let rest = b.get(p..).unwrap_or_default();
    let n = rest.iter().position(|&c| c == 0).unwrap_or(rest.len());
    (String::from_utf8_lossy(&rest[..n]).into_owned(), p + n + 1)
}

/// The readable contents of tags that have no picture or script of their own.
/// Empty when the tag is only shown as bytes.
pub fn details(tag: &Tag) -> Vec<Field> {
    let b = &tag.body;
    let mut out: Vec<Field> = Vec::new();
    let mut add = |name: &str, value: String, jump: Option<u16>| out.push(Field { name: name.into(), value, jump });
    let number = |p: usize| u16_at(b, p).unwrap_or(0);
    match tag.code {
        56 => {
            let mut p = 2;
            add("count", number(0).to_string(), None);
            for _ in 0..number(0) {
                if p + 2 > b.len() {
                    break;
                }
                let id = number(p);
                let (name, next) = zstr(b, p + 2);
                add(&format!("chid {id}"), name, Some(id));
                p = next;
            }
        }
        57 | 71 => {
            let (url, mut p) = zstr(b, 0);
            add("url", url, None);
            if tag.code == 71 {
                p += 2;
            }
            let count = number(p);
            add("count", count.to_string(), None);
            p += 2;
            for _ in 0..count {
                if p + 2 > b.len() {
                    break;
                }
                let id = number(p);
                let (name, next) = zstr(b, p + 2);
                add(&format!("chid {id}"), name, Some(id));
                p = next;
            }
        }
        4 | 26 | 70 => {
            if let Some(d) = depth(tag) {
                add("depth", d.to_string(), None);
            }
            match target_id(tag) {
                Some(id) => add("characterId", id.to_string(), Some(id)),
                None => add("characterId", "(keeps the character at this depth)".into(), None),
            }
            if tag.code != 4 {
                let flags = b.first().copied().unwrap_or(0);
                for (bit, what) in [(1, "move"), (4, "matrix"), (8, "color transform"), (16, "ratio"), (32, "name"), (64, "clip depth"), (128, "clip actions")] {
                    if flags & bit != 0 {
                        add("has", what.into(), None);
                    }
                }
            }
        }
        28 => add("depth", number(0).to_string(), None),
        9 => add("backgroundColor", format!("#{}", b.iter().take(3).map(|v| format!("{v:02x}")).collect::<String>()), None),
        43 => add("name", zstr(b, 0).0, None),
        69 => add("flags", format!("{:#010b}", b.first().copied().unwrap_or(0)), None),
        77 => add("metadata", zstr(b, 0).0, None),
        74 => {
            add("textID", number(0).to_string(), Some(number(0)));
            add("useFlashType", (b.get(2).copied().unwrap_or(0) >> 6).to_string(), None);
            add("gridFit", ((b.get(2).copied().unwrap_or(0) >> 3) & 7).to_string(), None);
        }
        78 => add("characterId", number(0).to_string(), Some(number(0))),
        73 => add("fontID", number(0).to_string(), Some(number(0))),
        1000 => {
            let version = number(0);
            add("version", format!("{}.{}", version >> 8, version & 0xff), None);
            let start = if version >= 0x10a { 8 } else { 4 };
            if version >= 0x10a {
                add("flags", u32::from(number(2)).to_string(), None);
            }
            add("bitmapFormat", number(start - 2).to_string(), None);
            if let Some((prefix, p)) = pstr(b, start) {
                add("prefix", prefix, None);
                if let Some((name, _)) = pstr(b, p) {
                    add("swfName", name, None);
                }
            }
        }
        1009 => {
            add("imageId", number(0).to_string(), None);
            add("bitmapFormat", number(4).to_string(), None);
            add("targetWidth", number(6).to_string(), None);
            add("targetHeight", number(8).to_string(), None);
            if let Some((export, p)) = pstr(b, 10) {
                add("exportName", export, None);
                if let Some((file, _)) = pstr(b, p) {
                    add("fileName", file, None);
                }
            }
        }
        1003 => {
            add("gradientId", number(0).to_string(), None);
            add("bitmapFormat", number(2).to_string(), None);
            add("gradientSize", number(4).to_string(), None);
            if let Some((file, _)) = pstr(b, 6) {
                add("fileName", file, None);
            }
        }
        _ => {}
    }
    out
}
