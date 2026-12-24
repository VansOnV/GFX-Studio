//! The list of edits made to the open file, to step back or forward to any of them.
use super::App;
use eframe::egui;

impl App {
    pub(crate) fn history_window(&mut self, ctx: &egui::Context) {
        if !self.history_open {
            return;
        }
        let mut open = true;
        let mut go: Option<(usize, usize)> = None;
        egui::Window::new("History").open(&mut open).default_width(340.0).default_height(380.0).show(ctx, |ui| {
            let Some(i) = self.current() else {
                ui.label("Open a file to see its edits.");
                return;
            };
            let doc = &self.docs[i];
            let (past, future) = doc.steps();
            ui.horizontal(|ui| {
                if ui.add_enabled(doc.can_undo(), egui::Button::new("Undo")).clicked() {
                    go = Some((i, past.len() - 1));
                }
                if ui.add_enabled(doc.can_redo(), egui::Button::new("Redo")).clicked() {
                    go = Some((i, past.len() + 1));
                }
                ui.weak(doc.title());
            });
            ui.weak("Click a line to go back or forward to that point. Making a new edit drops the greyed lines.");
            ui.separator();
            egui::ScrollArea::vertical().auto_shrink([false, false]).stick_to_bottom(true).show(ui, |ui| {
                if ui.selectable_label(past.is_empty(), "File as opened").clicked() {
                    go = Some((i, 0));
                }
                for (k, label) in past.iter().enumerate() {
                    if ui.selectable_label(k + 1 == past.len(), format!("{}.  {label}", k + 1)).clicked() {
                        go = Some((i, k + 1));
                    }
                }
                for (k, label) in future.iter().enumerate() {
                    let n = past.len() + k + 1;
                    let text = egui::RichText::new(format!("{n}.  {label}")).weak();
                    if ui.selectable_label(false, text).clicked() {
                        go = Some((i, n));
                    }
                }
                if past.is_empty() && future.is_empty() {
                    ui.add_space(6.0);
                    ui.weak("No edits yet.");
                }
            });
        });
        self.history_open = open;
        if let Some((i, n)) = go {
            let path = self.selected.filter(|s| s.doc == i).and_then(|s| self.path_of(s));
            match self.docs[i].go_to(n) {
                Ok(()) => {
                    self.after_edit(i, path);
                    self.say(if n == 0 { "Back to the file as opened".to_string() } else { format!("Moved to edit {n}") });
                }
                Err(e) => self.fail(e),
            }
        }
    }
}
