//! An open movie, its FFDec-style tree, and which characters use which.
use gfx_studio::info::{character_id, depth, exports, external_file, pstr, tag_name, target_id, u16_at};
use gfx_studio::{display, shape, Movie, Tag};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Folder {
    Shapes,
    Sprites,
    Texts,
    Images,
    Fonts,
    Frames,
    Others,
    Scripts,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Kind {
    Root,
    Header,
    Folder(Folder),
    /// A tag, by position: `[4, 2]` is the third child of the fifth top tag.
    Tag(Vec<usize>),
    /// A main timeline frame, or one of a sprite.
    Frame(Option<u16>, usize),
    Group,
}

pub struct Node {
    pub label: String,
    pub icon: &'static str,
    pub kind: Kind,
    pub kids: Vec<usize>,
    pub parent: Option<usize>,
    pub open: bool,
}

pub struct Doc {
    pub path: PathBuf,
    pub movie: Movie,
    pub names: HashMap<u16, String>,
    pub nodes: Vec<Node>,
    pub modified: bool,
    /// The tree lists every tag in file order instead of by kind.
    pub tag_list: bool,
    /// Whole-file snapshots to go back and forward through.
    history: Vec<Step>,
    future: Vec<Step>,
    /// Pictures of this movie's external images, from the loaded .ytd files.
    pub textures: crate::render::Textures,
    /// Top-level position of each character.
    pub characters: HashMap<u16, usize>,
    pub needed: BTreeMap<u16, BTreeSet<u16>>,
    pub dependents: BTreeMap<u16, BTreeSet<u16>>,
}

/// One step of the undo list: what the edit was called and the file as it was on the other side of it.
pub struct Step {
    pub label: String,
    data: Vec<u8>,
}

/// Snapshots older than this much memory are dropped.
const HISTORY_BYTES: usize = 400 << 20;
const HISTORY_STEPS: usize = 200;

pub const SHAPES: [u16; 4] = [2, 22, 32, 83];

fn folder_of(code: u16) -> Option<Folder> {
    Some(match code {
        2 | 22 | 32 | 83 => Folder::Shapes,
        39 => Folder::Sprites,
        11 | 33 | 37 => Folder::Texts,
        6 | 20 | 21 | 35 | 36 | 1001 | 1009 => Folder::Images,
        10 | 48 | 75 | 1005 => Folder::Fonts,
        0 | 1 | 12 | 26 | 28 | 43 | 59 | 70 => return None,
        _ => Folder::Others,
    })
}

fn icon_of(code: u16) -> &'static str {
    match folder_of(code) {
        Some(Folder::Shapes) => "shape16",
        Some(Folder::Sprites) => "sprite16",
        Some(Folder::Texts) => "text16",
        Some(Folder::Images) => "image16",
        Some(Folder::Fonts) => "font16",
        _ if code == 12 || code == 59 => "as16",
        _ => "othertag16",
    }
}

/// The name of a compacted font, which its tag stores after the id.
pub fn font_name(tag: &Tag) -> Option<String> {
    if tag.code != 1005 {
        return None;
    }
    let rest = tag.body.get(2..)?;
    Some(String::from_utf8_lossy(&rest[..rest.iter().position(|&c| c == 0)?]).into_owned())
}

/// Export name and file name of an external image.
pub fn image_names(tag: &Tag) -> (Option<String>, Option<String>) {
    let export = if tag.code == 1009 { pstr(&tag.body, 10).map(|x| x.0) } else { None };
    (export, external_file(tag))
}

impl Doc {
    pub fn tag(&self, path: &[usize]) -> Option<&Tag> {
        let mut tag = self.movie.tags.get(*path.first()?)?;
        for &i in &path[1..] {
            tag = tag.children.get(i)?;
        }
        Some(tag)
    }

    pub fn character(&self, id: u16) -> Option<&Tag> {
        self.characters.get(&id).map(|&i| &self.movie.tags[i])
    }

    pub fn title(&self) -> String {
        self.path.file_name().map_or_else(|| "movie".into(), |n| n.to_string_lossy().into_owned())
    }

    /// `DefineSprite (chid: 14, exp: "stallwarning")`, as FFDec writes it.
    pub fn tag_label(&self, tag: &Tag) -> String {
        let name = tag_name(tag.code);
        if matches!(tag.code, 4 | 26 | 28 | 70) {
            let id = target_id(tag).map(|id| {
                let export = self.names.get(&id).map(|e| format!(", exp: \"{e}\"")).unwrap_or_default();
                format!("chid: {id}{export}, ")
            });
            let depth = depth(tag).unwrap_or(0);
            return format!("{name} ({}dpt: {depth})", id.unwrap_or_default());
        }
        let body = &tag.body;
        let cstr = |at: usize| body.get(at..).map(|r| String::from_utf8_lossy(&r[..r.iter().position(|&c| c == 0).unwrap_or(r.len())]).into_owned());
        match tag.code {
            // One entry: FFDec spells out the character and its name.
            56 if u16_at(body, 0) == Some(1) => {
                if let (Some(id), Some(n)) = (u16_at(body, 2), cstr(4)) {
                    return format!("{name} (chid: {id}, exp: \"{n}\")");
                }
            }
            57 | 71 => {
                let url = cstr(0).unwrap_or_default();
                let at = url.len() + 1 + if tag.code == 71 { 2 } else { 0 };
                if u16_at(body, at) == Some(1) {
                    if let (Some(id), Some(n)) = (u16_at(body, at + 2), cstr(at + 4)) {
                        let imp = if n.starts_with("__Packages.") { n } else { format!("\"{n}\"") };
                        return format!("{name} (chid: {id}, imp: {imp})");
                    }
                }
            }
            43 => return match cstr(0).filter(|n| !n.is_empty()) {
                Some(n) => format!("{name} (name: \"{n}\")"),
                None => name.into(),
            },
            59 => {
                let id = u16_at(body, 0).unwrap_or(0);
                let export = self.names.get(&id).map(|e| format!(", exp: \"{e}\"")).unwrap_or_default();
                return format!("{name} (sid: {id}{export})");
            }
            1003 => return format!("{name} (gid: g{})", u16_at(body, 0).unwrap_or(0)),
            1002 => return format!("{name} (tid: ft{})", u32::from_le_bytes([0, 1, 2, 3].map(|i| body.get(i).copied().unwrap_or(0)))),
            73 | 13 | 62 | 88 => return format!("{name} (fid: {})", u16_at(body, 0).unwrap_or(0)),
            74 => return format!("{name} (tid: {})", u16_at(body, 0).unwrap_or(0)),
            78 => return format!("{name} (chid: {})", u16_at(body, 0).unwrap_or(0)),
            _ => {}
        }
        let Some(id) = character_id(tag).filter(|_| tag.code != 59 && tag.code != 1003) else { return name.into() };
        let mut label = format!("{name} (chid: {id}");
        let (own, _) = image_names(tag);
        if let Some(e) = self.names.get(&id).cloned().or(own) {
            label += &format!(", exp: \"{e}\"");
        }
        if let Some(f) = font_name(tag) {
            label += &format!(", fn: \"{f}\"");
        }
        if tag.code == 37 {
            if let Some(v) = display::parse_text(&tag.body).ok().map(|t| t.variable).filter(|v| !v.is_empty()) {
                label += &format!(", vn: \"{v}\"");
            }
        }
        if tag.code == 1009 {
            label += &format!(", iid: {id}");
        }
        label + ")"
    }

    pub fn script_path(path: &[usize]) -> String {
        path.iter().map(usize::to_string).collect::<Vec<_>>().join(".")
    }

    pub fn open(path: PathBuf) -> Result<Doc, String> {
        let data = std::fs::read(&path).map_err(|e| e.to_string())?;
        let movie = Movie::open(&data)?;
        let mut doc = Doc { path, movie, names: HashMap::new(), nodes: Vec::new(), modified: false, tag_list: false, history: Vec::new(), future: Vec::new(), textures: Default::default(), characters: HashMap::new(), needed: BTreeMap::new(), dependents: BTreeMap::new() };
        doc.refresh();
        Ok(doc)
    }

    /// Rebuilds everything derived from the tags, keeping which folders are open.
    pub fn refresh(&mut self) {
        let open: Vec<(Vec<String>, bool)> = (0..self.nodes.len()).map(|i| (self.chain(i), self.nodes[i].open)).collect();
        let open: HashMap<Vec<String>, bool> = open.into_iter().collect();
        self.names = exports(&self.movie.tags);
        self.index();
        self.build();
        for i in 0..self.nodes.len() {
            if let Some(&o) = open.get(&self.chain(i)) {
                self.nodes[i].open = o;
            }
        }
    }

    fn chain(&self, mut i: usize) -> Vec<String> {
        let mut out = vec![self.nodes[i].label.clone()];
        while let Some(p) = self.nodes[i].parent {
            out.push(self.nodes[p].label.clone());
            i = p;
        }
        out
    }

    fn index(&mut self) {
        self.characters.clear();
        self.needed.clear();
        self.dependents.clear();
        for (i, tag) in self.movie.tags.iter().enumerate() {
            let Some(id) = character_id(tag).filter(|_| !matches!(tag.code, 59 | 1003)) else { continue };
            self.characters.insert(id, i);
            let mut needs = BTreeSet::new();
            if tag.code == 39 {
                needs = display::placed_ids(&tag.children);
            } else if matches!(tag.code, 11 | 33) {
                needs.extend(display::parse_static_text(tag.code, &tag.body).ok().into_iter().flat_map(|t| t.records).filter_map(|r| r.font));
            } else if tag.code == 37 {
                needs.extend(display::parse_text(&tag.body).ok().and_then(|t| t.font));
            } else if SHAPES.contains(&tag.code) {
                if let Ok(s) = shape::parse(tag.code, &tag.body) {
                    for layer in &s.layers {
                        let fills = layer.fills.iter().chain(layer.lines.iter().map(|l| &l.fill));
                        needs.extend(fills.filter_map(|f| match f {
                            shape::Fill::Bitmap { id, .. } if *id != 65535 => Some(*id),
                            _ => None,
                        }));
                    }
                }
            }
            for &n in &needs {
                self.dependents.entry(n).or_default().insert(id);
            }
            self.needed.insert(id, needs);
        }
    }

    fn add(&mut self, parent: usize, label: String, icon: &'static str, kind: Kind) -> usize {
        let i = self.nodes.len();
        self.nodes.push(Node { label, icon, kind, kids: Vec::new(), parent: Some(parent), open: false });
        self.nodes[parent].kids.push(i);
        i
    }

    fn build(&mut self) {
        self.nodes = vec![Node { label: self.title(), icon: "flash16", kind: Kind::Root, kids: Vec::new(), parent: None, open: true }];
        self.add(0, "header".into(), "header16", Kind::Header);
        let folders = [
            (Folder::Shapes, "shapes", "foldershapes16"),
            (Folder::Sprites, "sprites", "foldersprites16"),
            (Folder::Texts, "texts", "foldertexts16"),
            (Folder::Images, "images", "folderimages16"),
            (Folder::Fonts, "fonts", "folderfonts16"),
            (Folder::Frames, "frames", "folderframes16"),
            (Folder::Others, "others", "folderothers16"),
        ];
        let tags = std::mem::take(&mut self.movie.tags);
        if self.tag_list {
            self.list_tags(0, &tags, &mut Vec::new());
            self.movie.tags = tags;
            return;
        }
        // Settings that belong to one character hang under it, as in FFDec.
        let owners: BTreeSet<u16> = tags.iter().filter(|t| !matches!(t.code, 59 | 1003)).filter_map(character_id).collect();
        let mut attached: HashMap<u16, Vec<usize>> = HashMap::new();
        for (i, t) in tags.iter().enumerate().filter(|(_, t)| matches!(t.code, 73 | 74 | 78 | 13 | 62 | 88)) {
            if let Some(id) = u16_at(&t.body, 0).filter(|id| owners.contains(id)) {
                attached.entry(id).or_default().push(i);
            }
        }
        let is_attached = |i: usize| attached.values().any(|v| v.contains(&i));
        for (folder, label, icon) in folders {
            if folder == Folder::Frames {
                let count = tags.iter().filter(|t| t.code == 1).count();
                if count > 0 {
                    let f = self.add(0, label.into(), icon, Kind::Folder(folder));
                    for n in 0..count.min(2000) {
                        self.add(f, format!("frame {}", n + 1), "frame16", Kind::Frame(None, n));
                    }
                }
                continue;
            }
            let mut node = None;
            for (i, tag) in tags.iter().enumerate().filter(|(i, t)| folder_of(t.code) == Some(folder) && !is_attached(*i)) {
                let f = *node.get_or_insert_with(|| self.add(0, label.into(), icon, Kind::Folder(folder)));
                let item = self.add(f, self.tag_label(tag), icon_of(tag.code), Kind::Tag(vec![i]));
                if let Some(list) = character_id(tag).filter(|_| !matches!(tag.code, 59 | 1003)).and_then(|id| attached.get(&id)) {
                    for &k in list {
                        self.add(item, self.tag_label(&tags[k]), icon_of(tags[k].code), Kind::Tag(vec![k]));
                    }
                }
                if tag.code == 39 {
                    let id = u16_at(&tag.body, 0).unwrap_or(0);
                    let (mut frame, mut holder) = (0, None);
                    for (j, child) in tag.children.iter().enumerate() {
                        if child.code == 0 {
                            continue;
                        }
                        let h = *holder.get_or_insert_with(|| self.add(item, format!("frame {}", frame + 1), "frame16", Kind::Frame(Some(id), frame)));
                        if child.code == 1 {
                            frame += 1;
                            holder = None;
                        } else {
                            self.add(h, self.tag_label(child), icon_of(child.code), Kind::Tag(vec![i, j]));
                        }
                    }
                }
            }
        }
        self.build_scripts(&tags);
        self.movie.tags = tags;
    }

    fn list_tags(&mut self, parent: usize, tags: &[Tag], path: &mut Vec<usize>) {
        for (i, tag) in tags.iter().enumerate() {
            if tag.code == 0 {
                continue;
            }
            path.push(i);
            let node = self.add(parent, self.tag_label(tag), icon_of(tag.code), Kind::Tag(path.clone()));
            self.list_tags(node, &tag.children, path);
            path.pop();
        }
    }

    pub fn node_of(&self, path: &[usize]) -> Option<usize> {
        self.nodes.iter().position(|n| matches!(&n.kind, Kind::Tag(p) if p == path))
    }

    /// Runs a change, remembering the file as it was so it can be undone.
    pub fn edit<T>(&mut self, change: impl FnOnce(&mut Movie) -> Result<T, String>) -> Result<T, String> {
        self.edit_as("Edit", change)
    }

    /// Like `edit`, with a name for the history list.
    pub fn edit_as<T>(&mut self, label: &str, change: impl FnOnce(&mut Movie) -> Result<T, String>) -> Result<T, String> {
        let before = self.movie.save();
        match change(&mut self.movie) {
            Ok(out) => {
                self.history.push(Step { label: label.into(), data: before });
                let mut bytes: usize = self.history.iter().map(|s| s.data.len()).sum();
                while self.history.len() > HISTORY_STEPS || (bytes > HISTORY_BYTES && self.history.len() > 1) {
                    bytes -= self.history.remove(0).data.len();
                }
                self.future.clear();
                self.modified = true;
                self.refresh();
                Ok(out)
            }
            Err(e) => {
                // A change that failed half way is not kept.
                self.movie = Movie::open(&before)?;
                Err(e)
            }
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.history.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.future.is_empty()
    }

    /// Names of the edits made, oldest first, and of the ones undone, next to redo first.
    pub fn steps(&self) -> (Vec<&str>, Vec<&str>) {
        (self.history.iter().map(|s| s.label.as_str()).collect(), self.future.iter().rev().map(|s| s.label.as_str()).collect())
    }

    /// Goes one step back or forward. Returns the name of the edit, or None when there is nothing to go to.
    pub fn undo(&mut self, redo: bool) -> Result<Option<String>, String> {
        let (from, to) = if redo { (&mut self.future, &mut self.history) } else { (&mut self.history, &mut self.future) };
        let Some(step) = from.pop() else { return Ok(None) };
        let label = step.label;
        to.push(Step { label: label.clone(), data: self.movie.save() });
        self.movie = Movie::open(&step.data)?;
        self.modified = true;
        self.refresh();
        Ok(Some(label))
    }

    /// Moves to the state after `n` edits (0 is the file as it was opened or last reloaded).
    pub fn go_to(&mut self, n: usize) -> Result<(), String> {
        while self.history.len() > n {
            self.undo(false)?;
        }
        while self.history.len() < n && !self.future.is_empty() {
            self.undo(true)?;
        }
        Ok(())
    }

    fn build_scripts(&mut self, tags: &[Tag]) {
        // Sprites that hold frame scripts, then the top timeline's.
        let mut classes: BTreeMap<String, Vec<(String, Vec<usize>)>> = BTreeMap::new();
        let mut inits = Vec::new();
        for (i, tag) in tags.iter().enumerate().filter(|(_, t)| t.code == 59) {
            let id = u16_at(&tag.body, 0).unwrap_or(0);
            match self.names.get(&id).and_then(|n| n.strip_prefix("__Packages.")) {
                Some(full) => {
                    let (package, class) = full.rsplit_once('.').unwrap_or(("<default package>", full));
                    classes.entry(package.into()).or_default().push((class.into(), vec![i]));
                }
                None => inits.push((id, i)),
            }
        }
        let has_sprite_scripts = tags.iter().any(|t| t.code == 39 && t.children.iter().any(|c| c.code == 12));
        let mut frame = 0;
        let mut top = Vec::new();
        for (i, tag) in tags.iter().enumerate() {
            match tag.code {
                1 => frame += 1,
                12 => top.push((frame, vec![i])),
                _ => {}
            }
        }
        if classes.is_empty() && inits.is_empty() && top.is_empty() && !has_sprite_scripts {
            return;
        }
        // The order FFDec uses: default package, packages, sprites, frames.
        let root = self.add(0, "scripts".into(), "folderscripts16", Kind::Folder(Folder::Scripts));
        let (mut named, unnamed): (Vec<_>, Vec<_>) = inits.into_iter().partition(|(id, _)| self.names.contains_key(id));
        if !named.is_empty() {
            named.sort_by_key(|(id, _)| self.names[id].clone());
            let p = self.add(root, "<default package>".into(), "package16", Kind::Group);
            for (id, i) in named {
                self.add(p, self.names[&id].clone(), "asclass16", Kind::Tag(vec![i]));
            }
        }
        if !classes.is_empty() {
            let packages = self.add(root, "__Packages".into(), "package16", Kind::Group);
            for (package, mut list) in classes {
                list.sort();
                let p = if package == "<default package>" { packages } else { self.add(packages, package, "package16", Kind::Group) };
                for (class, path) in list {
                    self.add(p, class, "asclass16", Kind::Tag(path));
                }
            }
        }
        for (i, tag) in tags.iter().enumerate().filter(|(_, t)| t.code == 39) {
            let (mut frame, mut group, mut holder) = (0, None, None);
            for (j, child) in tag.children.iter().enumerate() {
                if child.code == 1 {
                    frame += 1;
                    holder = None;
                } else if child.code == 12 {
                    let label = self.tag_label(tag);
                    let g = *group.get_or_insert_with(|| self.add(root, label, "sprite16", Kind::Group));
                    let h = *holder.get_or_insert_with(|| self.add(g, format!("frame {}", frame + 1), "frame16", Kind::Group));
                    self.add(h, "DoAction".into(), "as16", Kind::Tag(vec![i, j]));
                }
            }
        }
        for (id, i) in unnamed {
            let g = self.add(root, format!("DefineSprite (chid: {id})"), "sprite16", Kind::Group);
            self.add(g, "DoInitAction".into(), "as16", Kind::Tag(vec![i]));
        }
        let mut shown: Option<(usize, usize)> = None;
        for (frame, path) in top {
            let holder = match shown {
                Some((f, h)) if f == frame => h,
                _ => self.add(root, format!("frame {}", frame + 1), "frame16", Kind::Group),
            };
            shown = Some((frame, holder));
            self.add(holder, "DoAction".into(), "as16", Kind::Tag(path));
        }
    }

    pub fn open_parents(&mut self, node: usize) {
        let mut p = self.nodes[node].parent;
        while let Some(n) = p {
            self.nodes[n].open = true;
            p = self.nodes[n].parent;
        }
    }

    /// The node showing a top-level character, with its folder opened.
    pub fn reveal(&mut self, id: u16) -> Option<usize> {
        let want = vec![*self.characters.get(&id)?];
        let i = self.nodes.iter().position(|n| n.kind == Kind::Tag(want.clone()) && n.icon != "as16" && n.icon != "asclass16")?;
        self.open_parents(i);
        Some(i)
    }

    /// Writes through a temporary file, keeping one backup of the original.
    pub fn save(&mut self, path: PathBuf) -> Result<(), String> {
        let data = self.movie.save();
        let with = |suffix: &str| {
            let mut s = path.clone().into_os_string();
            s.push(suffix);
            PathBuf::from(s)
        };
        let backup = with(".bak");
        if path.exists() && !backup.exists() {
            std::fs::copy(&path, &backup).map_err(|e| format!("could not make a backup: {e}"))?;
        }
        crate::safety::backup(&path);
        let temp = with(".tmp");
        std::fs::write(&temp, data).map_err(|e| e.to_string())?;
        std::fs::rename(&temp, &path).map_err(|e| e.to_string())?;
        crate::safety::clear_recovery(&path);
        crate::safety::add_recent(&path);
        self.path = path;
        self.nodes[0].label = self.title();
        self.modified = false;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn movie() -> Doc {
        // A bare movie: header, one ShowFrame, End.
        let mut file = b"FWS\x08".to_vec();
        let body: Vec<u8> = vec![0x08, 0, 0, 0, 0, 0x0c, 0x01, 0, 0x40, 0, 0, 0];
        file.extend((8 + body.len() as u32).to_le_bytes());
        file.extend(&body);
        let path = std::env::temp_dir().join(format!("gfxstudio_history_{}.swf", std::process::id()));
        std::fs::write(&path, &file).unwrap();
        let doc = Doc::open(path.clone()).unwrap();
        let _ = std::fs::remove_file(path);
        doc
    }

    #[test]
    fn edits_are_listed_by_name_and_can_be_jumped_between() {
        let mut d = movie();
        let base = d.movie.tags.len();
        for name in ["first", "second", "third"] {
            d.edit_as(name, |m| {
                m.append(vec![gfx_studio::edit::new_tag(9, vec![1, 2, 3])]);
                Ok(())
            })
            .unwrap();
        }
        assert_eq!(d.steps().0, ["first", "second", "third"]);
        d.go_to(1).unwrap();
        assert_eq!(d.movie.tags.len(), base + 1);
        assert_eq!(d.steps(), (vec!["first"], vec!["second", "third"]));
        d.go_to(3).unwrap();
        assert_eq!(d.movie.tags.len(), base + 3);
        d.go_to(0).unwrap();
        assert_eq!(d.movie.tags.len(), base);
        assert!(!d.can_undo() && d.can_redo());
        // A new edit drops what was undone.
        d.edit_as("new", |m| {
            m.append(vec![gfx_studio::edit::new_tag(9, vec![])]);
            Ok(())
        })
        .unwrap();
        assert_eq!(d.steps(), (vec!["new"], vec![]));
    }
}
