use super::*;

pub struct Pane {
    pub(super) key: &'static str,
    initial: f32,
    pub(super) preferred: f32,
    saved: f32,
}

impl Pane {
    fn new(key: &'static str, initial: f32) -> Self {
        let saved = (!cfg!(test))
            .then(|| kde::get(key))
            .flatten()
            .and_then(|s| s.parse::<f32>().ok())
            .filter(|n| n.is_finite() && *n > 0.)
            .unwrap_or(initial);
        Self {
            key,
            initial,
            preferred: saved,
            saved,
        }
    }

    pub(super) fn save(&mut self) {
        if self.preferred != self.saved {
            self.saved = self.preferred;
            #[cfg(not(test))]
            kde::set(self.key, self.saved);
        }
    }

    pub(super) fn reset(&mut self) {
        self.preferred = self.initial;
        self.save();
    }

    // Clamp to the current window without overwriting the user's preferred size.
    pub fn size(&self, min: f32, max: f32) -> f32 {
        self.preferred.max(min).min(max.max(0.))
    }

    fn field(&mut self, ui: &mut Ui, name: &str, min: f32) {
        ui.label(name);
        let r = ui.add(
            DragValue::new(&mut self.preferred)
                .range(min..=8192.)
                .suffix(" px"),
        );
        if r.changed() || r.drag_stopped() {
            if !r.dragged() {
                self.save();
            }
            ui.ctx().request_repaint();
        }
        ui.end_row();
    }

    pub fn handle(&mut self, ui: &mut Ui, bounds: Rect, horizontal: bool, min: f32, max: f32) {
        let axis = usize::from(horizontal);
        let cross = 1 - axis;
        let mut hit = bounds;
        let split = bounds.max[axis];
        hit.min[axis] = split - 6.;
        hit.max[axis] = split + 6.;
        let response = ui
            .interact(
                hit,
                Id::unique(("divider", self.key)),
                Sense::click_and_drag(),
            )
            .on_hover_cursor(if horizontal {
                CursorIcon::ResizeVertical
            } else {
                CursorIcon::ResizeHorizontal
            })
            .on_hover_text("Drag to resize · Double-click to reset");
        if response.double_clicked() {
            self.reset();
            ui.ctx().request_repaint();
        } else if (response.dragged() || response.drag_stopped())
            && let Some(pos) = response.interact_pointer_pos()
        {
            self.preferred = (pos[axis] - bounds.min[axis])
                .round()
                .max(min)
                .min(max.max(min));
            if response.drag_stopped() {
                self.save();
            }
            ui.ctx().request_repaint();
        }
        let colors = kde::palette();
        let active = response.hovered() || response.dragged();
        let line = if active {
            colors.accent
        } else {
            colors.muted.gamma_multiply(0.34)
        };
        let mut ends = [hit.min, hit.max];
        for p in &mut ends {
            p[axis] = split;
        }
        ui.painter()
            .line_segment(ends, Stroke::new(if active { 2. } else { 1. }, line));
        let mut mark = hit.center();
        mark[cross] -= 16.;
        let mut end = hit.center();
        end[cross] += 16.;
        ui.painter().line_segment(
            [mark, end],
            Stroke::new(
                3.,
                if active {
                    colors.accent
                } else {
                    colors.muted.gamma_multiply(0.5)
                },
            ),
        );
    }
}

pub struct Panes {
    pub locations: Pane,
    pub history: Pane,
    pub files: Pane,
    pub message: Pane,
}

impl Default for Panes {
    fn default() -> Self {
        Self {
            locations: Pane::new("locations_width", 204.),
            history: Pane::new("history_width", 360.),
            message: Pane::new("message_height", 38.),
            files: Pane::new("files_height", 186.),
        }
    }
}

impl App {
    pub fn settings_button(&mut self, ui: &mut Ui) {
        if ui
            .button("Settings")
            .on_hover_text("Settings  Ctrl+,")
            .clicked()
        {
            self.settings = true;
        }
        if self.help.local.running() && ui.button("MCP on").clicked() {
            self.help.open("MCP Server");
        }
    }

    pub fn settings_dialog(&mut self, ctx: &Context) {
        let dialog = Modal::new(Id::unique("settings")).show(ctx, |ui| {
            ui.set_width(420_f32.min((ctx.content_rect().width() - 48.).max(220.)));
            ui.horizontal(|ui|{ui.heading("Settings");if ui.button("MCP Server").clicked(){self.help.open("MCP Server");ui.close();}});
            ui.add_space(6.);
            kde::preferences(ui);
            ui.add_space(8.);
            ui.separator();
            ui.strong("Workspace layout");
            Grid::new("workspace-sizes").show(ui, |ui|{
                self.panes.locations.field(ui,"Locations width",126.);
                self.panes.history.field(ui,"History width",162.);
                self.panes.message.field(ui,"Commit message height",30.);
                self.panes.files.field(ui,"File list height",48.);
            });
            ui.label("Drag a divider or enter a size. Panels shrink to fit the window. Double-click a divider to reset it.");
            ui.add_space(6.);
            ui.horizontal(|ui| {
                if ui.button("Reset layout").clicked() {
                    self.panes.locations.reset();
                    self.panes.history.reset();
                    self.panes.files.reset();
                    self.panes.message.reset();
                    ctx.request_repaint();
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if primary(ui, "Done") {
                        ui.close();
                    }
                });
            });
        });
        if dialog.should_close() {
            self.settings = false;
        }
    }
}
