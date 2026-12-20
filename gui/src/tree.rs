//! The tree on the left, drawn like Swing's: elbow lines and small +/- boxes.
use crate::doc::{Doc, Kind, SHAPES};
use crate::theme::{self, Icons};
use eframe::egui::{self, pos2, vec2, Align2, Rect, Sense, Stroke, Ui};

fn row_h() -> f32 {
    if theme::modern() { 24.0 } else { 17.0 }
}


#[derive(Clone, Copy, PartialEq)]
pub struct Selection {
    pub doc: usize,
    pub node: usize,
}

#[derive(Clone, Copy, PartialEq)]
pub enum NewTag {
    Shape,
    ShapeFromSvg,
    Sprite,
    Font,
    Place,
    Remove,
    ShowFrame,
    FrameLabel,
    DoAction,
}

#[derive(Clone, Copy)]
pub enum Command {
    ExpandAll,
    CollapseAll,
    TagList,
    Hex,
    Export,
    RawEdit,
    Undo,
    Redo,
    Jump(u16),
    Replace(bool),
    ReplaceWithTag,
    ReplaceReferences,
    Linkage,
    Remove,
    RemoveDependents,
    /// Take every glyph of a font from a TrueType or OpenType file.
    ReplaceFont,
    /// A new tag next to the selected one; true for after it.
    Add(NewTag, bool),
    /// A new character or placement on the main timeline.
    Append(NewTag),
    Clone,
    Move(bool),
    /// Rewrite the shape as another DefineShape version.
    ConvertShape(u16),
    /// Into another open file, with or without what it needs.
    CopyTo(usize, bool),
    Copy(bool),
    Cut(bool),
    Paste(bool),
    Close,
}

struct Row {
    doc: usize,
    node: usize,
    depth: usize,
    /// For each ancestor level, whether its line continues below this row.
    lines: Vec<bool>,
    last: bool,
}

fn collect(docs: &[Doc], doc: usize, node: usize, depth: usize, lines: &mut Vec<bool>, last: bool, out: &mut Vec<Row>) {
    out.push(Row { doc, node, depth, lines: lines.clone(), last });
    let n = &docs[doc].nodes[node];
    if n.open {
        if depth > 0 {
            lines.push(!last);
        }
        for (k, &child) in n.kids.iter().enumerate() {
            collect(docs, doc, child, depth + 1, lines, k + 1 == n.kids.len(), out);
        }
        if depth > 0 {
            lines.pop();
        }
    }
}

pub fn set_open(doc: &mut Doc, node: usize, open: bool) {
    let mut stack = vec![node];
    while let Some(n) = stack.pop() {
        doc.nodes[n].open = open;
        stack.extend(doc.nodes[n].kids.iter().copied());
    }
}

/// Draws the tree; returns a newly clicked node and any context menu choice.
pub fn show(ui: &mut Ui, icons: &Icons, docs: &mut [Doc], selected: Option<Selection>, clipboard: bool, scroll_to: &mut bool) -> (Option<Selection>, Option<(Selection, Command)>) {
    let mut rows = Vec::new();
    for (d, doc) in docs.iter().enumerate() {
        if !doc.nodes.is_empty() {
            collect(docs, d, 0, 0, &mut Vec::new(), true, &mut rows);
        }
    }
    let (mut clicked, mut action, mut toggle) = (None, None, None);
    let mut area = egui::ScrollArea::both().auto_shrink([false, false]).id_salt("tree");
    if std::mem::take(scroll_to) {
        if let Some(i) = selected.and_then(|s| rows.iter().position(|r| r.doc == s.doc && r.node == s.node)) {
            area = area.vertical_scroll_offset((i as f32 * row_h() - ui.available_height() / 2.0).max(0.0));
        }
    }
    ui.spacing_mut().item_spacing.y = 0.0;
    area.show_rows(ui, row_h(), rows.len(), |ui, range| {
        let line = Stroke::new(1.0, theme::line());
        for row in &rows[range] {
            let node = &docs[row.doc].nodes[row.node];
            let here = Selection { doc: row.doc, node: row.node };
            let chosen = selected == Some(here);
            let label_color = if chosen && theme::modern() { theme::on_accent() } else { theme::text() };
            let galley = ui.fonts(|f| f.layout_no_wrap(node.label.clone(), theme::font(12.0), label_color));
            let text_x = 4.0 + row.depth as f32 * indent() + 18.0;
            let width = (text_x + galley.size().x + 8.0).max(ui.available_width());
            let (rect, r) = ui.allocate_exact_size(vec2(width, row_h()), Sense::click());
            let y = rect.center().y;
            let level_x = |d: usize| rect.left() + 8.0 + d as f32 * indent();
            let modern = theme::modern();
            if modern {
                let h = theme::anim(ui, r.id.with("hover"), r.hovered());
                let sel = theme::anim(ui, r.id.with("sel"), selected == Some(here));
                let row_rect = Rect::from_min_max(pos2(rect.left() + 2.0, rect.top() + 1.0), pos2(rect.right() - 2.0, rect.bottom() - 1.0));
                let p = ui.painter();
                if h > 0.0 {
                    p.rect_filled(row_rect, 8.0, theme::alpha(theme::text(), 0.07 * h));
                }
                if sel > 0.0 {
                    p.rect_filled(row_rect, 8.0, theme::alpha(theme::accent(), sel));
                }
            }
            let p = ui.painter();
            let line = if modern { Stroke::NONE } else { line };
            for (level, &continues) in row.lines.iter().enumerate() {
                if continues {
                    p.vline(level_x(level), rect.top()..=rect.bottom(), line);
                }
            }
            if row.depth > 0 {
                let x = level_x(row.depth - 1);
                p.vline(x, rect.top()..=if row.last { y } else { rect.bottom() }, line);
                p.hline(x..=x + 14.0, y, line);
            }
            let left = rect.left() + text_x;
            let mut boxed = false;
            if !node.kids.is_empty() && row.depth > 0 {
                let c = pos2(level_x(row.depth - 1), y);
                let square = Rect::from_center_size(c, vec2(9.0, 9.0));
                if modern {
                    let st = Stroke::new(1.5, if chosen { theme::on_accent() } else { theme::blue_text() });
                    let a = if node.open {
                        [c + vec2(-3.5, -1.5), c + vec2(0.0, 2.0), c + vec2(3.5, -1.5)]
                    } else {
                        [c + vec2(-1.5, -3.5), c + vec2(2.0, 0.0), c + vec2(-1.5, 3.5)]
                    };
                    p.line_segment([a[0], a[1]], st);
                    p.line_segment([a[1], a[2]], st);
                } else {
                    p.rect(square, 1.0, theme::surface(), line);
                    p.hline(c.x - 2.5..=c.x + 2.5, c.y, Stroke::new(1.0, theme::text()));
                    if !node.open {
                        p.vline(c.x, c.y - 2.5..=c.y + 2.5, Stroke::new(1.0, theme::text()));
                    }
                }
                boxed = r.clicked() && r.interact_pointer_pos().is_some_and(|q| square.expand(4.0).contains(q));
            }
            if selected == Some(here) && !modern {
                p.rect_filled(Rect::from_min_size(pos2(left - 2.0, rect.top()), vec2(galley.size().x + 4.0, row_h())), 0.0, theme::select());
            }
            icons.paint(ui, node.icon, pos2(left - 10.0, y), 16.0, true);
            ui.painter().galley(pos2(left, y - galley.size().y / 2.0), galley, theme::text());
            if boxed {
                toggle = Some((here, false));
            } else if r.double_clicked() {
                toggle = Some((here, true));
            } else if r.clicked() || r.secondary_clicked() {
                clicked = Some(here);
            }
            r.context_menu(|ui| {
                if let Some(c) = menu(ui, icons, docs, here, clipboard) {
                    action = Some((here, c));
                }
            });
        }
    });
    if let Some((sel, select)) = toggle {
        let node = &mut docs[sel.doc].nodes[sel.node];
        if !node.kids.is_empty() {
            node.open = !node.open;
        }
        if select {
            clicked = Some(sel);
        }
    }
    (clicked, action)
}

fn item(ui: &mut Ui, icons: &Icons, icon: &str, text: &str, on: bool) -> bool {
    let (rect, r) = ui.allocate_exact_size(vec2(290.0, 18.0), if on { Sense::click() } else { Sense::hover() });
    if on && r.hovered() {
        ui.painter().rect_filled(rect, 2.0, theme::orange());
    }
    if !icon.is_empty() {
        icons.paint(ui, icon, pos2(rect.left() + 11.0, rect.center().y), 16.0, on);
    }
    let color = if on { theme::text() } else { theme::disabled() };
    theme::label(ui, pos2(rect.left() + 26.0, rect.center().y), Align2::LEFT_CENTER, text, 12.0, color);
    let clicked = on && r.clicked();
    if clicked {
        ui.close_menu();
    }
    clicked
}

fn new_tags(ui: &mut Ui, icons: &Icons, inside_sprite: bool, make: impl Fn(NewTag) -> Command, out: &mut Option<Command>) {
    let list = [
        (NewTag::Shape, "shape16", "Shape (empty square)"),
        (NewTag::ShapeFromSvg, "shape16", "Shape from SVG file..."),
        (NewTag::Sprite, "sprite16", "Sprite (empty)"),
        (NewTag::Font, "font16", "Font from TTF/OTF..."),
        (NewTag::Place, "addtag16", "PlaceObject2..."),
        (NewTag::Remove, "addtag16", "RemoveObject2..."),
        (NewTag::ShowFrame, "frame16", "ShowFrame"),
        (NewTag::FrameLabel, "addtag16", "FrameLabel..."),
        (NewTag::DoAction, "as16", "DoAction (empty script)"),
    ];
    for (tag, icon, text) in list {
        // A sprite's timeline cannot define characters.
        let defines = matches!(tag, NewTag::Shape | NewTag::ShapeFromSvg | NewTag::Sprite | NewTag::Font);
        if item(ui, icons, icon, text, !(inside_sprite && defines)) {
            *out = Some(make(tag));
        }
    }
}

/// The right-click menu, in FFDec's order.
fn menu(ui: &mut Ui, icons: &Icons, docs: &[Doc], here: Selection, clipboard: bool) -> Option<Command> {
    ui.set_min_width(290.0);
    let doc = &docs[here.doc];
    let node = &doc.nodes[here.node];
    let mut out = None;
    macro_rules! entry {
        ($icon:expr, $text:expr, $on:expr, $command:expr) => {
            if item(ui, icons, $icon, $text, $on) {
                out = Some($command);
            }
        };
    }
    if !node.kids.is_empty() {
        entry!("collapse16", "Expand all", true, Command::ExpandAll);
        entry!("expand16", "Collapse all", true, Command::CollapseAll);
        ui.separator();
    }
    let path = match &node.kind {
        Kind::Tag(path) => Some(path),
        _ => None,
    };
    let tag = path.and_then(|p| doc.tag(p));
    let Some(tag) = tag else {
        // Folders and the file itself.
        entry!("exportsel16", "Export selection", true, Command::Export);
        entry!("viewhex16", "Show Hex dump", true, Command::Hex);
        entry!("", "Undo   Ctrl+Z", doc.can_undo(), Command::Undo);
        entry!("", "Redo   Ctrl+Y", doc.can_redo(), Command::Redo);
        ui.separator();
        ui.menu_button("      Add new tag", |ui| {
            ui.set_min_width(240.0);
            new_tags(ui, icons, false, Command::Append, &mut out);
        });
        entry!("", "Paste from tag clipboard", clipboard, Command::Paste(true));
        if node.parent.is_none() {
            ui.separator();
            entry!("close16", "Close", true, Command::Close);
        }
        return out;
    };
    let inside = path.is_some_and(|p| p.len() > 1);
    let id = gfx_studio::edit::defines(tag);
    let shape = SHAPES.contains(&tag.code);
    entry!("taglist16", "Show in Tag list", !doc.tag_list, Command::TagList);
    entry!("viewhex16", "Show Hex dump", true, Command::Hex);
    entry!("play32", "Show in the Flash Player", false, Command::Hex);
    entry!("exportsel16", "Export selection", true, Command::Export);
    entry!("edit16", "Raw edit", true, Command::RawEdit);
    entry!("", "Undo   Ctrl+Z", doc.can_undo(), Command::Undo);
    entry!("", "Redo   Ctrl+Y", doc.can_redo(), Command::Redo);
    ui.separator();
    if let Some(target) = gfx_studio::info::target_id(tag).filter(|t| doc.characters.contains_key(t)) {
        entry!("", &format!("Jump to character (chid: {target})"), true, Command::Jump(target));
    }
    if shape {
        entry!("replace16", "Replace...", true, Command::Replace(false));
        entry!("importshapeupdatebounds16", "Replace - update bounds...", true, Command::Replace(true));
    }
    if shape {
        ui.menu_button("      Convert shape type", |ui| {
            ui.set_min_width(200.0);
            for (code, name) in [(2, "DefineShape"), (22, "DefineShape2"), (32, "DefineShape3"), (83, "DefineShape4")] {
                if item(ui, icons, "", name, tag.code != code) {
                    out = Some(Command::ConvertShape(code));
                }
            }
        });
    }
    if tag.code == 1005 {
        entry!("replace16", "Replace... (TTF/OTF)", true, Command::ReplaceFont);
    }
    if id.is_some() {
        entry!("", "Replace with other character tag...", true, Command::ReplaceWithTag);
        entry!("", "Replace references with other character ID...", true, Command::ReplaceReferences);
        entry!("", "Set AS linkage...", !inside, Command::Linkage);
    }
    ui.separator();
    entry!("close16", "Remove   DEL", true, Command::Remove);
    entry!("closeall16", "Remove with dependencies   SHIFT+DEL", true, Command::RemoveDependents);
    for (text, after) in [("      Add tag before", false), ("      Add tag after", true)] {
        ui.menu_button(text, |ui| {
            ui.set_min_width(240.0);
            new_tags(ui, icons, inside, |t| Command::Add(t, after), &mut out);
        });
    }
    entry!("", "Clone", true, Command::Clone);
    ui.menu_button("      Move tag", |ui| {
        ui.set_min_width(160.0);
        if item(ui, icons, "", "Up", true) {
            out = Some(Command::Move(false));
        }
        if item(ui, icons, "", "Down", true) {
            out = Some(Command::Move(true));
        }
    });
    ui.separator();
    for (text, deps) in [("      Copy tag to", false), ("      Copy tag with dependencies to", true)] {
        ui.add_enabled_ui(docs.len() > 1, |ui| {
            ui.menu_button(text, |ui| {
                ui.set_min_width(260.0);
                for (i, other) in docs.iter().enumerate().filter(|(i, _)| *i != here.doc) {
                    if item(ui, icons, "flash16", &other.title(), true) {
                        out = Some(Command::CopyTo(i, deps));
                    }
                }
            });
        });
    }
    entry!("", "Copy to tag clipboard", true, Command::Copy(false));
    entry!("", "Copy to tag clipboard with dependencies", true, Command::Copy(true));
    entry!("", "Cut to tag clipboard   CTRL+X", true, Command::Cut(false));
    entry!("", "Cut with dependencies   CTRL+SHIFT+X", true, Command::Cut(true));
    entry!("", "Paste before", clipboard, Command::Paste(false));
    entry!("", "Paste after", clipboard, Command::Paste(true));
    out
}

fn indent() -> f32 {
    if theme::modern() { 18.0 } else { 20.0 }
}
