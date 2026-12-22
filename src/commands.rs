use super::*;
use crate::mcp::{Reply, catalog, confirm, index, need, tool};
use serde_json::{Value as V, json};
pub fn session() -> App {
    App::default()
}
pub fn tools() -> Vec<V> {
    let s = json!({"type":"string"});
    let b = json!({"type":"boolean"});
    let n = json!({"type":"integer","minimum":0});
    vec![
        tool(
            "app_command",
            "Run an exact list_commands action. Use path for repository or changed file, url for clone, branch for local branch, reference for filter, id for commit, query for Search, message for Commit, hunk for a zero-based block. Git writes and network actions require confirm=true.",
            json!({"command":{"type":"string","enum":catalog()},"path":s,"url":s,"branch":s,"reference":s,"id":s,"query":s,"message":s,"hunk":n,"lines":s,"staged":b,"confirm":b}),
            &["command"],
        ),
        tool(
            "open_repository",
            "Open an existing trusted working tree.",
            json!({"path":s}),
            &["path"],
        ),
        tool(
            "history",
            "List commits, graph connections, author and references. Use full reference from get_state, or empty for all.",
            json!({"query":s,"reference":s,"limit":n}),
            &[],
        ),
        tool(
            "diff",
            "Inspect a changed file by exact repository-relative path. Set staged for the index. Hunk numbers begin at zero.",
            json!({"path":s,"staged":b}),
            &["path"],
        ),
        tool(
            "show_commit",
            "View a commit patch by full ID returned by history.",
            json!({"id":s}),
            &["id"],
        ),
        tool(
            "stage",
            "Stage or unstage one changed file or one zero-based hunk. With hunk, optionally pass lines as comma-separated zero-based body rows excluding the @@ header. Requires confirm=true.",
            json!({"path":s,"unstage":b,"hunk":n,"lines":s,"confirm":b}),
            &["path", "confirm"],
        ),
        tool(
            "resolve_conflict",
            "Inspect a conflicted text path. To save and stage, supply original verbatim, resolutions as a JSON-encoded list of replacement strings including newlines in block order, and confirm=true.",
            json!({"path":s,"resolutions":s,"original":s,"confirm":b}),
            &["path"],
        ),
        tool(
            "commit",
            "Commit the staged changes locally. Requires a message and confirm=true.",
            json!({"message":s,"confirm":b}),
            &["message", "confirm"],
        ),
        tool(
            "dismiss",
            "Close help or settings, or cancel a pending dialog.",
            json!({}),
            &[],
        ),
    ]
}
fn state(e: &App) -> V {
    json!({"version":env!("CARGO_PKG_VERSION"),"repository":e.dir,"branch":e.branch,"references":e.refs,"merging":e.merging,"status":e.status,"status_failed":e.status_failed,"selected":e.selected,"help":e.help.page,"busy":e.worker.is_some(),"changes":e.changes.iter().map(|c|json!({"path":c.file,"staged":c.staged,"code":c.code})).collect::<Vec<_>>()})
}
fn settings(e: &mut App, c: &Context, cmd: &str, a: &V) -> Reply {
    let mut sizes = json!({});
    let p = &mut e.panes;
    let key = a["key"].as_str().unwrap_or("");
    let value = a["value"].as_str().unwrap_or("");
    let mut applied = false;
    for (pane, min) in [
        (&mut p.locations, 126.),
        (&mut p.history, 162.),
        (&mut p.files, 48.),
        (&mut p.message, 30.),
    ] {
        if cmd == "Reset layout" {
            pane.reset();
        }
        if cmd == "set_setting" && pane.key == key {
            pane.preferred = value
                .parse()
                .ok()
                .filter(|n| (min..=8192.).contains(n))
                .ok_or("Invalid size")?;
            pane.save();
            applied = true;
        }
        sizes[pane.key] = json!(pane.preferred);
    }
    let choices = kde::choices();
    if cmd == "set_setting" && !applied {
        match key {
            "theme" if choices.iter().any(|n| n == value) => {
                kde::set("scheme", if value == "Follow KDE" { "" } else { value })
            }
            "scale" => {
                let n = value
                    .parse::<u16>()
                    .ok()
                    .filter(|n| (85..=140).contains(n))
                    .ok_or("Scale must be 85–140")?;
                kde::set("scale", n);
                c.set_zoom_factor(n as f32 / 100.);
            }
            _ => return Err("Unknown setting or theme".into()),
        }
    }
    Ok(
        json!({"panels":sizes,"scale":kde::scale(),"theme":kde::get("scheme").filter(|s|!s.is_empty()).unwrap_or_else(||"Follow KDE".into()),"choices":choices}),
    )
}
pub fn dispatch(e: &mut App, c: &Context, name: &str, a: &V) -> Reply {
    if a.get("lines").is_some()
        && (a.get("hunk").is_none()
            || !(name == "stage"
                || matches!(a["command"].as_str(), Some("Stage hunk" | "Unstage hunk"))))
    {
        return Err("Provide a hunk with selected lines".into());
    }
    let cmd = match name {
        "app_command" => need(a, "command")?,
        "open_repository" => "Open repository",
        "show_commit" => "Show commit",
        "commit" => "Commit",
        "diff" => "Preview file",
        "stage" => match (a["unstage"] == true, a.get("hunk").is_some()) {
            (true, true) => "Unstage hunk",
            (true, false) => "Unstage",
            (false, true) => "Stage hunk",
            (false, false) => "Stage",
        },
        _ => name,
    };
    if cmd == "get_state" {
        return Ok(state(e));
    }
    if cmd == "dismiss" {
        e.help.page.clear();
        e.settings = false;
        e.confirm = None;
        e.resolver = None;
        e.cloning = false;
        return Ok(state(e));
    }
    if e.resolver.is_some() || e.worker.is_some() || e.confirm.is_some() || e.cloning {
        return Err("Finish the pending operation first".into());
    }
    match cmd {
        "list_settings" | "set_setting" | "Reset layout" => return settings(e, c, cmd, a),
        "Settings" => {
            e.settings = true;
            return settings(e, c, cmd, a);
        }
        page if help::PAGES.contains(&page) => {
            e.help.open(page);
            return Ok(state(e));
        }
        "Open repository" | "Create repository" | "Clone repository" => {
            let path = PathBuf::from(need(a, "path")?);
            match cmd {
                "Create repository" => {
                    confirm(a)?;
                    git(&path, &["init"])?;
                }
                "Clone repository" => {
                    confirm(a)?;
                    let url = need(a, "url")?;
                    if url.contains("::") || url.starts_with('-') || url.contains(['\n', '\r']) {
                        return Err("Unsupported repository address".into());
                    }
                    git(&path, &["clone", "--", url, "."])?;
                }
                _ => {}
            }
            git(&path, &["rev-parse", "--show-toplevel"])?;
            e.open(path);
            return Ok(state(e));
        }
        _ => {}
    }
    let dir = e.dir.clone().ok_or("Open a repository first")?;
    if cmd == "Refresh" {
        e.refresh_feedback();
        return Ok(state(e));
    }
    if matches!(
        cmd,
        "history" | "Search" | "Filter history" | "All commits" | "Load more"
    ) {
        if cmd == "Load more" {
            e.count = e.count.saturating_add(300);
        }
        if cmd == "All commits" {
            e.filter.clear();
            e.query.clear();
        }
        if let Some(reference) = a["reference"].as_str() {
            if !reference.is_empty() && !e.refs.iter().any(|r| r == reference) {
                return Err("Select a reference from get_state".into());
            }
            e.filter = reference.into();
        } else if cmd == "Filter history" {
            return Err("Missing reference".into());
        }
        if let Some(n) = a["limit"].as_u64() {
            e.count = n.clamp(1, 10000) as usize;
        }
        if cmd == "Search" || cmd == "history" {
            e.query = a["query"].as_str().unwrap_or("").into();
        }
        e.refresh();
        if matches!(cmd, "Filter history" | "All commits")
            && let Some(item) = e.history.first()
        {
            e.select(item.id.clone());
        }
        return Ok(V::Array(e.history.iter().map(|h|json!({"id":h.id,"subject":h.subject,"info":h.info,"refs":h.refs,"lane":h.lane,"edges":h.edges})).collect()));
    }
    if cmd == "Changes" {
        e.working(None);
        e.refresh();
        return Ok(state(e));
    }
    if matches!(cmd, "Show commit" | "Copy ID" | "Cherry-pick" | "Revert") {
        let id = a["id"].as_str().unwrap_or(&e.selected).to_owned();
        if !e.history.iter().any(|h| h.id == id) {
            return Err("Choose a loaded commit ID".into());
        }
        if cmd == "Copy ID" {
            c.copy_text(id.clone());
            return Ok(json!({"id":id}));
        }
        if cmd == "Show commit" {
            e.select(id);
            return Ok(json!({"patch":e.patch}));
        }
    }
    let file = a["path"].as_str().unwrap_or("");
    let staged = cmd.starts_with("Unstage") || (cmd == "Preview file" && a["staged"] == true);
    let changes = changes(&dir)?;
    let changed = || {
        changes
            .iter()
            .find(|f| f.file == file && f.staged == staged)
            .ok_or("Choose a changed path and the correct staged side")
    };
    if cmd == "resolve_conflict" {
        let f = changed()?;
        if f.code != 'U' {
            return Err("Choose a conflicted file".into());
        }
        let r = resolve::Resolver::open(&dir, file)?.api(&dir, a)?;
        if r["staged"] == true {
            e.refresh()
        }
        return Ok(r);
    }
    if cmd == "Preview file" {
        let f = changed()?;
        e.working(Some(f.clone()));
        return Ok(json!({"patch":e.patch,"hunks":hunks(&e.patch).len()}));
    }
    confirm(a)?;
    let id = a["id"].as_str().unwrap_or(&e.selected);
    let branch = a["branch"].as_str().unwrap_or("");
    let full = format!("refs/heads/{branch}");
    let args = match cmd {
        "Stage" | "Unstage" => {
            changed()?;
            if !staged {
                vec!["add", "--", file]
            } else if git(&dir, &["rev-parse", "--verify", "HEAD"]).is_ok() {
                vec!["restore", "--staged", "--", file]
            } else {
                vec!["rm", "--cached", "--", file]
            }
        }
        "Stage hunk" | "Unstage hunk" => {
            let f = changed()?;
            let patch = diff(&dir, f)?;
            if f.code != 'M' || patch.contains("old mode ") {
                return Err("This file requires whole-file staging".into());
            }
            let parts = hunks(&patch);
            let (_, body) = parts.get(index(a, "hunk")?).ok_or("No such hunk")?;
            if let Some(lines) = a["lines"].as_str() {
                let rows = lines
                    .split(',')
                    .map(|s| s.trim().parse::<usize>())
                    .collect::<std::result::Result<_, _>>()
                    .map_err(|_| "Expected row numbers")?;
                let selected = partial::partial(&patch, index(a, "hunk")?, staged, &rows)?;
                apply(&dir, &selected, staged)?;
            } else {
                apply(&dir, body, staged)?;
            }
            e.refresh();
            return Ok(state(e));
        }
        "Stage all" | "Unstage all" => {
            if changes.iter().any(|c| c.code == 'U') {
                return Err("Resolve and stage conflicted files individually".into());
            }
            if staged {
                vec!["reset", "--", "."]
            } else {
                vec!["add", "-A"]
            }
        }
        "Use ours" | "Use theirs" => {
            if changed()?.code != 'U' {
                return Err("Expected a conflicted file".into());
            }
            vec![
                "checkout",
                if cmd == "Use ours" {
                    "--ours"
                } else {
                    "--theirs"
                },
                "--",
                file,
            ]
        }
        "Commit" => {
            let message = need(a, "message")?;
            if message.trim().is_empty() {
                return Err("Enter a commit message".into());
            }
            vec!["commit", "-m", message]
        }
        "Create branch" => {
            if branch.starts_with('-') || branch.is_empty() {
                return Err("Enter a valid branch name".into());
            }
            git(&dir, &["check-ref-format", &full])?;
            vec!["switch", "-c", branch]
        }
        "Switch branch" | "Merge into current branch" => {
            if !e.refs.contains(&full) {
                return Err("Choose a local branch".into());
            }
            if cmd == "Switch branch" {
                vec!["switch", "--", branch]
            } else {
                vec!["merge", "--no-edit", &full]
            }
        }
        "Cherry-pick" => vec!["cherry-pick", id],
        "Revert" => vec!["revert", "--no-edit", id],
        "Stash" => vec!["stash", "push"],
        "Apply stash" => vec!["stash", "apply"],
        "Pull" => vec!["pull", "--ff-only"],
        "Fetch" => vec!["fetch", "--all"],
        "Push" => vec!["push"],
        _ => return Err("Unknown action".into()),
    };
    let result = git(&dir, &args);
    if result.is_ok() && cmd == "Commit" {
        e.message.clear();
    }
    e.selected.clear();
    e.finish(result.clone());
    result?;
    Ok(state(e))
}
