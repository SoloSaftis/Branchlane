use super::*;
use std::{collections::BTreeSet, path::Path, sync::LazyLock};
use syntect::{easy::HighlightLines, highlighting::ThemeSet, parsing::SyntaxSet};
static SYNTAX: LazyLock<SyntaxSet> = LazyLock::new(SyntaxSet::load_defaults_nonewlines);
static THEMES: LazyLock<ThemeSet> = LazyLock::new(ThemeSet::load_defaults);
#[derive(Default)]
pub struct Review {
    side: bool,
    context: usize,
    hunk: usize,
    rows: BTreeSet<usize>,
    anchor: Option<usize>,
}
impl Review {
    pub fn reset(&mut self) {
        *self = Self {
            side: self.side,
            context: 3,
            ..Default::default()
        }
    }
}
fn difference(a: &str, b: &str) -> std::ops::Range<usize> {
    let start = a
        .chars()
        .zip(b.chars())
        .take_while(|(x, y)| x == y)
        .map(|(x, _)| x.len_utf8())
        .sum::<usize>();
    let tail = a[start..]
        .chars()
        .rev()
        .zip(b[start..].chars().rev())
        .take_while(|(x, y)| x == y)
        .map(|(x, _)| x.len_utf8())
        .sum::<usize>();
    start..a.len() - tail
}
fn code(p: &Painter, pos: Pos2, s: &str, other: Option<&str>, file: &str, accent: Color32) {
    let colors = kde::palette();
    let mut job = text::LayoutJob::default();
    let highlight = other.map_or(0..0, |b| difference(s, b));
    let mut offset = 0;
    let mut append = |text: &str, color| {
        let end = offset + text.len();
        let mut i = offset;
        for j in [highlight.start, highlight.end, end] {
            if i < j && j <= end {
                job.append(
                    &text[i - offset..j - offset],
                    0.,
                    TextFormat {
                        font_id: FontId::monospace(13.),
                        color,
                        background: if highlight.contains(&i) {
                            colors.view.lerp_to_gamma(accent, 0.38)
                        } else {
                            Color32::TRANSPARENT
                        },
                        ..Default::default()
                    },
                );
                i = j;
            }
        }
        offset = end;
    };
    let ext = file.rsplit('.').next().unwrap_or("");
    if s.len() < 3000
        && let Some(syn) = SYNTAX.find_syntax_by_extension(match ext {
            "tsx" | "ts" | "jsx" => "js",
            other => other,
        })
        && let Some(theme) = THEMES.themes.get(if colors.dark {
            "base16-ocean.dark"
        } else {
            "InspiredGitHub"
        })
        && let Ok(spans) = HighlightLines::new(syn, theme).highlight_line(s, &SYNTAX)
    {
        for (style, text) in spans {
            let c = style.foreground;
            append(
                text,
                Color32::from_rgb(c.r, c.g, c.b).lerp_to_gamma(colors.text, 0.22),
            )
        }
    } else {
        append(s, colors.text)
    }
    p.galley(pos, p.layout_job(job), colors.text);
}
fn pair_rows(lines: &[&str]) -> Vec<[Option<usize>; 2]> {
    let mut rows = vec![];
    let mut i = 0;
    while i < lines.len() {
        let start = i;
        while i < lines.len() && lines[i].starts_with('-') {
            i += 1
        }
        let mid = i;
        while i < lines.len() && lines[i].starts_with('+') {
            i += 1
        }
        if start == i {
            rows.push([Some(i), Some(i)]);
            i += 1;
            continue;
        }
        for j in 0..(mid - start).max(i - mid) {
            rows.push([
                (start + j < mid).then_some(start + j),
                (mid + j < i).then_some(mid + j),
            ]);
        }
    }
    rows
}
impl Review {
    fn block(&mut self, ui: &mut Ui, num: usize, h: &str, file: &str, editable: bool, width: f32) {
        let mut all = h.lines();
        let header = all.next().unwrap_or("");
        let mut nums = header.split_whitespace().skip(1).take(2).map(|s| {
            s.get(1..)
                .and_then(|s| s.split(',').next()?.parse::<usize>().ok())
                .unwrap_or(0)
        });
        let mut old = nums.next().unwrap_or(0);
        let mut new = nums.next().unwrap_or(0);
        let lines: Vec<_> = all.collect();
        let mut numbers = Vec::new();
        for line in &lines {
            numbers.push((old, new));
            old += usize::from(!line.starts_with(['+', '\\']));
            new += usize::from(!line.starts_with(['-', '\\']));
        }
        let rows = pair_rows(&lines);
        let mut partners = vec![None; lines.len()];
        for [a, b] in &rows {
            if let (Some(i), Some(j)) = (*a, *b)
                && i != j
            {
                partners[i] = Some(j);
                partners[j] = Some(i);
            }
        }
        let colors = kde::palette();
        ui.colored_label(colors.link, RichText::new(header).monospace());
        let columns = if self.side { 2 } else { 1 };
        let longest = lines.iter().map(|l| l.len()).max().unwrap_or(0).min(16384);
        let col = if self.side {
            (width / 2.).max(136.)
        } else {
            width.max(66. + 8. * longest as f32)
        };
        let step = ui.text_style_height(&TextStyle::Monospace).max(17.) + 4.;
        let count = if self.side { rows.len() } else { lines.len() };
        let (area, _) = ui.allocate_exact_size(
            vec2(col * columns as f32, count as f32 * step),
            Sense::hover(),
        );
        if !ui.is_rect_visible(area) {
            return;
        }
        let start = ((ui.clip_rect().top() - area.top()) / step).max(0.) as usize;
        let end = (start + (ui.clip_rect().height() / step).ceil() as usize + 2).min(count);
        for row in start..end {
            for side in 0..columns {
                let rect = Rect::from_min_size(
                    area.min + vec2(col * side as f32, row as f32 * step),
                    vec2(col, step),
                );
                let Some(i) = (if self.side {
                    rows[row][side]
                } else {
                    Some(row)
                }) else {
                    ui.painter().rect_filled(rect, 0, colors.alternate);
                    continue;
                };
                let line = lines[i];
                let sign = line.chars().next().unwrap_or(' ');
                let changed = matches!(sign, '+' | '-');
                let mut hover = false;
                if changed && editable {
                    let r = ui.interact(
                        rect,
                        ui.scope_id().with(("edit", num, i)),
                        Sense::click_and_drag(),
                    );
                    hover = r.hovered();
                    if r.clicked() || r.drag_started() {
                        if self.hunk != num {
                            self.rows.clear();
                            self.anchor = None;
                            self.hunk = num;
                        }
                        let (shift, ctrl) = ui.input(|i| (i.modifiers.shift, i.modifiers.command));
                        let origin = if shift { self.anchor.unwrap_or(i) } else { i };
                        let toggle = self.rows.contains(&i)
                            && (ctrl || self.rows.len() == 1)
                            && !shift
                            && !r.drag_started();
                        if !ctrl {
                            self.rows.clear()
                        }
                        self.anchor = Some(origin);
                        if toggle {
                            self.rows.remove(&i);
                        } else {
                            self.range(&lines, origin, i);
                        }
                    }
                    if r.dragged()
                        && let Some(p) = r.interact_pointer_pos()
                    {
                        let at = (((p.y - area.top()) / step).max(0.) as usize).min(count - 1);
                        let target = if self.side {
                            rows[at][side].or(rows[at][1 - side]).unwrap()
                        } else {
                            at
                        };
                        self.rows.clear();
                        self.range(&lines, i, target);
                        ui.ctx().request_repaint();
                    }
                    r.on_hover_text("Click or drag to select lines · Ctrl toggles · Shift extends");
                }
                let ink = match sign {
                    '+' => colors.positive,
                    '-' => colors.negative,
                    _ => colors.muted,
                };
                let p = ui.painter_at(rect);
                if self.hunk == num && self.rows.contains(&i) {
                    p.rect_filled(rect, 0, colors.view.lerp_to_gamma(colors.selection, 0.55));
                    p.vline(
                        rect.left() + 2.,
                        rect.y_range(),
                        Stroke::new(3., colors.accent),
                    );
                } else if changed || hover {
                    p.rect_filled(
                        rect,
                        0,
                        colors
                            .view
                            .lerp_to_gamma(ink, if hover { 0.25 } else { 0.13 }),
                    );
                }
                let n = if sign == '-' || (self.side && side == 0) {
                    numbers[i].0
                } else {
                    numbers[i].1
                };
                p.text(
                    pos2(rect.left() + 54., rect.center().y),
                    Align2::RIGHT_CENTER,
                    format!("{n} {sign}"),
                    FontId::monospace(12.),
                    ink,
                );
                let text = |j: usize| lines[j].get(1..).unwrap_or("").replace('\t', "    ");
                if self.side && line.len() as f32 * 8. > col - 60. {
                    ui.interact(
                        rect,
                        ui.scope_id().with(("full", num, i, side)),
                        Sense::hover(),
                    )
                    .on_hover_text(line);
                }
                let other = partners[i].map(text);
                code(
                    &p,
                    rect.min + vec2(61., 2.),
                    &text(i),
                    other.as_deref(),
                    file,
                    ink,
                );
            }
        }
    }
    fn range(&mut self, lines: &[&str], a: usize, b: usize) {
        self.rows
            .extend((a.min(b)..=a.max(b)).filter(|&i| lines[i].starts_with(['+', '-'])));
    }
}
impl App {
    pub fn review_panel(&mut self, ui: &mut Ui, d: &Path) {
        let file = self.file.clone();
        let editable =
            file.as_ref().is_some_and(|f| f.code == 'M') && !self.patch.contains("\nold mode ");
        let staged = file.as_ref().is_some_and(|f| f.staged);
        let has_diff = (file
            .as_ref()
            .is_some_and(|f| matches!(f.code, 'M' | 'A' | 'D'))
            || !self.selected.is_empty())
            && self.patch.contains("\n@@ ");
        let mut apply_part = None;
        let mut reload = false;
        if has_diff {
            ui.horizontal_wrapped(|ui| {
                if editable {
                    let selected = !self.review.rows.is_empty();
                    let label = match (staged, selected) {
                        (true, true) => "Unstage lines",
                        (true, false) => "Unstage hunk",
                        (false, true) => "Stage lines",
                        _ => "Stage hunk",
                    };
                    if ui.button(label).clicked() {
                        apply_part = Some(if selected { self.review.hunk } else { 0 })
                    }
                    if selected
                        && ui
                            .button(format!("Clear ({})", self.review.rows.len()))
                            .clicked()
                    {
                        self.review.rows.clear();
                    }
                }
                ui.toggle_value(&mut self.review.side, "Side by side");
                if self.review.context < 3 {
                    self.review.context = 3
                }
                reload = ui
                    .add(
                        DragValue::new(&mut self.review.context)
                            .range(3..=500)
                            .prefix("Context "),
                    )
                    .on_hover_text("Drag to expand or contract the surrounding lines")
                    .changed();
            });
        }
        if reload {
            self.review.rows.clear();
            self.review.anchor = None;
            self.review.hunk = 0;
            if let Some(f) = &file {
                self.patch = diff_context(d, f, self.review.context).unwrap_or_else(|e| e)
            } else {
                let n = self.review.context;

                self.patch = self.commit_patch(n);
            }
        }
        let width = ui.available_width() - 12.;
        ScrollArea::both()
            .id_salt((
                "patch",
                &self.selected,
                &file.as_ref().map(|f| (&f.file, f.staged)),
            ))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 1.;
                if !has_diff {
                    return draw(ui, &self.patch);
                }
                let mut index = 0;
                for part in self.patch.split("\ndiff --git ") {
                    let mut blocks = part.split("\n@@ ");
                    let header = blocks.next().unwrap_or("");
                    let path = file
                        .as_ref()
                        .map(|f| f.file.as_str())
                        .or_else(|| header.lines().find_map(|l| l.strip_prefix("+++ b/")))
                        .unwrap_or("");
                    if !editable {
                        draw(ui, header);
                    }
                    for block in blocks {
                        if editable
                            && index > 0
                            && ui
                                .button(if staged { "Unstage hunk" } else { "Stage hunk" })
                                .clicked()
                        {
                            self.review.rows.clear();
                            apply_part = Some(index)
                        }
                        self.review
                            .block(ui, index, &format!("@@ {block}"), path, editable, width);
                        index += 1;
                    }
                }
            });
        if let Some(index) = apply_part
            && let Some(f) = file
        {
            let r = (|| {
                if diff_context(d, &f, self.review.context)? != self.patch {
                    return Err("File changed. Refresh and select again.".into());
                }
                let body = if self.review.rows.is_empty() {
                    hunks(&self.patch)
                        .get(index)
                        .ok_or("Missing hunk")?
                        .1
                        .clone()
                } else {
                    partial::partial(&self.patch, index, staged, &self.review.rows)?
                };
                apply(d, &body, staged)
            })();
            self.finish(r)
        }
    }
}
