use super::*;
use serde_json::{Value, json};
use std::{fs, io::Write, path::Path};
struct Block {
    before: String,
    ours: String,
    theirs: String,
    base: Option<String>,
    merged: String,
    done: bool,
}
pub struct Resolver {
    path: String,
    original: String,
    index: String,
    blocks: Vec<Block>,
    tail: String,
    current: usize,
    error: String,
}
fn parse(text: &str) -> std::result::Result<(Vec<Block>, String), String> {
    let mut lines = text.split_inclusive('\n').peekable();
    let mut blocks = Vec::new();
    let mut before = String::new();
    while let Some(line) = lines.next() {
        if !line.starts_with("<<<<<<< ") {
            before.push_str(line);
            continue;
        }
        let mut read = || -> std::result::Result<(String, &str), String> {
            let mut body = String::new();
            for l in lines.by_ref() {
                if l.starts_with("<<<<<<< ") {
                    return Err("Nested conflict markers require manual review".into());
                }
                if l.starts_with("||||||| ")
                    || l.trim_end() == "======="
                    || l.starts_with(">>>>>>> ")
                {
                    return Ok((body, l));
                }
                body.push_str(l)
            }
            Err("Incomplete conflict markers".into())
        };
        let (ours, mut marker) = read()?;
        let mut base = None;
        if marker.starts_with("||||||| ") {
            let (value, next) = read()?;
            marker = next;
            base = Some(value)
        }
        if marker.trim_end() != "=======" {
            return Err("Missing conflict separator".into());
        }
        let (theirs, end) = read()?;
        if !end.starts_with(">>>>>>> ") {
            return Err("Missing end marker".into());
        }
        blocks.push(Block {
            before: std::mem::take(&mut before),
            ours,
            theirs,
            base,
            merged: String::new(),
            done: false,
        });
    }
    if blocks.is_empty() {
        return Err("No standard text markers. Review the file before staging manually.".into());
    }
    Ok((blocks, before))
}
impl Resolver {
    pub fn open(dir: &Path, file: &str) -> std::result::Result<Self, String> {
        let path = dir.join(file);
        let meta = fs::symlink_metadata(&path).map_err(|e| e.to_string())?;
        if !meta.is_file() || meta.len() > 8 * 1024 * 1024 {
            return Err("Choose a regular text file up to 8 MiB".into());
        }
        let index = git(dir, &["ls-files", "-u", "-z", "--", file])?;
        if index.is_empty() {
            return Err("No pending conflict".into());
        }
        let original = fs::read_to_string(&path).map_err(|e| e.to_string())?;
        if original.contains('\0') {
            return Err("Binary files require whole-file resolution".into());
        }
        let (blocks, tail) = parse(&original)?;
        Ok(Self {
            path: file.into(),
            original,
            index,
            blocks,
            tail,
            current: 0,
            error: String::new(),
        })
    }
    fn save(&self, dir: &Path) -> Result {
        let mut result = String::new();
        for b in &self.blocks {
            if !b.done {
                return Err("Resolve each block first".into());
            }
            result.push_str(&b.before);
            result.push_str(&b.merged)
        }
        result.push_str(&self.tail);
        let p = dir.join(&self.path);
        let write = || -> std::io::Result<()> {
            let mut temp = tempfile::NamedTempFile::new_in(p.parent().unwrap())?;
            temp.write_all(result.as_bytes())?;
            let meta = fs::symlink_metadata(&p)?;
            if !meta.is_file()
                || fs::read(&p)? != self.original.as_bytes()
                || git(dir, &["ls-files", "-u", "-z", "--", &self.path])
                    .ok()
                    .as_ref()
                    != Some(&self.index)
            {
                return Err(std::io::Error::other(
                    "File or index changed. Cancel and refresh before resolving.",
                ));
            }
            temp.as_file().set_permissions(meta.permissions())?;
            temp.persist(&p)?;
            Ok(())
        };
        write().map_err(|e| e.to_string())?;
        git(dir, &["add", "--", &self.path])
            .map_err(|e| format!("Saved but not staged. Review the file and stage manually. {e}"))
    }
    pub fn api(&mut self, dir: &Path, a: &Value) -> crate::mcp::Reply {
        if let Some(raw) = a["resolutions"].as_str() {
            crate::mcp::confirm(a)?;
            let parts: Vec<String> = serde_json::from_str(raw)
                .map_err(|_| "Expected a JSON list of replacement strings")?;
            if parts.len() != self.blocks.len() || a["original"] != self.original {
                return Err("Review the current original and supply one result per block".into());
            }
            for (block, text) in self.blocks.iter_mut().zip(parts) {
                block.merged = text;
                block.done = true
            }
            self.save(dir)?;
            return Ok(json!({"staged":true}));
        }
        Ok(
            json!({"original":self.original,"blocks":self.blocks.iter().map(|b|json!({"ours":b.ours,"theirs":b.theirs,"base":b.base})).collect::<Vec<_>>() }),
        )
    }
    pub fn show(&mut self, ctx: &Context, dir: &Path) -> bool {
        let mut close = false;
        let response = Modal::new(Id::unique("merge-editor")).show(ctx, |ui| {
            let width = (ctx.content_rect().width() - 80.).clamp(240., 1240.);
            ui.set_width(width);
            ui.heading(format!("Resolve · {}", self.path));
            let n = self.blocks.len();
            let left = self.blocks.iter().filter(|b| !b.done).count();
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(self.current > 0, Button::new("Previous"))
                    .clicked()
                {
                    self.current -= 1
                }
                ui.label(format!("Conflict {} of {n}", self.current + 1));
                if ui
                    .add_enabled(self.current + 1 < n, Button::new("Next"))
                    .clicked()
                {
                    self.current += 1
                }
                ui.label(format!("{left} unresolved"));
            });
            let after = self
                .blocks
                .get(self.current + 1)
                .map_or(&self.tail, |block| &block.before)
                .lines()
                .take(2)
                .collect::<Vec<_>>()
                .join("\n");
            let b = &mut self.blocks[self.current];
            let before = b
                .before
                .lines()
                .rev()
                .take(2)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect::<Vec<_>>()
                .join("\n");
            if !before.is_empty() {
                ui.add(Label::new(RichText::new(before).weak().monospace()).truncate());
            }
            let height = (ctx.content_rect().height() - 344.).clamp(84., 290.);
            ui.push_id(self.current, |ui| {
                let mut choose = None;
                ui.columns(3, |cols| {
                    for (i, col) in cols.iter_mut().enumerate() {
                        let label = ["Use current", "Use both", "Use incoming"][i];
                        if col.button(label).clicked() {
                            choose = Some(i)
                        }
                        col.strong(["Current branch", "Merged result", "Incoming branch"][i]);
                        ScrollArea::both()
                            .id_salt(("conflict", i))
                            .auto_shrink([false, false])
                            .max_height(height)
                            .show(col, |ui| {
                                if i == 1 {
                                    if ui
                                        .add(
                                            TextEdit::multiline(&mut b.merged)
                                                .code_editor()
                                                .desired_width(ui.available_width())
                                                .desired_rows(8),
                                        )
                                        .changed()
                                    {
                                        b.done = true;
                                    }
                                } else {
                                    ui.monospace(if i == 0 { &b.ours } else { &b.theirs });
                                }
                            });
                    }
                });
                if let Some(i) = choose {
                    b.merged = match i {
                        0 => b.ours.clone(),
                        1 => format!("{}{}", b.ours, b.theirs),
                        _ => b.theirs.clone(),
                    };
                    b.done = true;
                }
                if !after.is_empty() {
                    ui.add(Label::new(RichText::new(after).weak().monospace()).truncate());
                }
                if let Some(base) = &b.base {
                    ui.collapsing("Common ancestor", |ui| {
                        ScrollArea::vertical().max_height(80.).show(ui, |ui| {
                            ui.monospace(base);
                        });
                    });
                }
                ui.checkbox(&mut b.done, "Resolved · keep the middle text");
            });
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                if ui.button("Cancel").clicked() {
                    close = true
                }
                if ui
                    .add_enabled(
                        self.blocks.iter().all(|b| b.done),
                        Button::new("Save and stage"),
                    )
                    .clicked()
                {
                    match self.save(dir) {
                        Ok(_) => close = true,
                        Err(e) => self.error = e,
                    }
                }
                if !self.error.is_empty() {
                    ui.colored_label(ui.visuals().error_fg_color, &self.error);
                }
            });
        });
        close || response.should_close()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn diff3_and_multiple_blocks() {
        let (b,t)=parse("a\n<<<<<<< HEAD\none\n||||||| base\nold\n=======\ntwo\n>>>>>>> other\nnext\n<<<<<<< HEAD\n=======\nthree\n>>>>>>> other\nend").unwrap();
        assert_eq!(b.len(), 2);
        assert_eq!(b[0].base.as_deref(), Some("old\n"));
        assert_eq!(b[1].before, "next\n");
        assert_eq!(t, "end");
        assert!(parse("<<<<<<< HEAD\nmissing\n").is_err());
    }
}
