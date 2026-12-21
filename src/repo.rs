use std::{
    io::Write,
    path::Path,
    process::{Command, Stdio},
};
pub type Result = std::result::Result<String, String>;
pub fn git(dir: &Path, args: &[&str]) -> Result {
    execute(dir, args, None)
}
fn execute(dir: &Path, args: &[&str], patch: Option<&str>) -> Result {
    let mut child = Command::new("git")
        .current_dir(dir)
        .args(["--literal-pathspecs", "-c", "color.ui=false"])
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_EDITOR", "true")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    if let Some(body) = patch {
        child
            .stdin
            .take()
            .unwrap()
            .write_all(body.as_bytes())
            .map_err(|e| e.to_string())?;
    }
    let o = child.wait_with_output().map_err(|e| e.to_string())?;
    if !o.status.success() {
        let message = [o.stderr, o.stdout]
            .into_iter()
            .map(|data| String::from_utf8_lossy(&data).trim().to_owned())
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("\n");
        return Err(if message.is_empty() {
            format!("Git operation failed ({})", o.status)
        } else {
            message
        });
    }
    String::from_utf8(o.stdout).map_err(|_| "Cannot display non-UTF-8 data safely".into())
}
pub fn apply(dir: &Path, patch: &str, reverse: bool) -> Result {
    let mut args = vec!["apply", "--cached", "--whitespace=nowarn"];
    if reverse {
        args.push("-R");
    }
    execute(dir, &args, Some(patch))
}
pub fn hunks(diff: &str) -> Vec<(&str, String)> {
    let mut points: Vec<_> = diff.match_indices("\n@@ ").map(|(i, _)| i + 1).collect();
    if points.is_empty() {
        return vec![];
    }
    let header = &diff[..points[0]];
    points.push(diff.len());
    points
        .windows(2)
        .map(|p| {
            let h = &diff[p[0]..p[1]];
            (h, format!("{header}{h}"))
        })
        .collect()
}
#[derive(Default)]
pub struct Commit {
    pub id: String,
    pub subject: String,
    pub info: String,
    pub refs: String,
    pub incoming: usize,
    pub lane: usize,
    pub edges: Vec<(usize, usize)>,
}
pub fn history(dir: &Path, n: usize, reference: &str) -> Vec<Commit> {
    let mut lanes: Vec<String> = vec![];
    git(
        dir,
        &[
            "log",
            "--no-color",
            if reference.is_empty() {
                "--all"
            } else {
                reference
            },
            "--date-order",
            &format!("-{n}"),
            "--format=%H%x1f%P%x1f%s%x1f%an  ·  %ar%x1f%D",
        ],
    )
    .unwrap_or_default()
    .lines()
    .filter_map(|line| {
        let mut parts = line.splitn(5, '\x1f');
        let id = parts.next()?.to_string();
        let parents = parts.next()?;
        let incoming = lanes.len();
        let lane = lanes.iter().position(|i| i == &id).unwrap_or_else(|| {
            lanes.push(id.clone());
            lanes.len() - 1
        });
        let before = lanes.clone();
        lanes.remove(lane);
        for p in parents.split_whitespace().rev() {
            if !lanes.iter().any(|v| v == p) {
                lanes.insert(lane, p.into())
            }
        }
        let mut edges = vec![];
        for (i, v) in before.iter().enumerate() {
            for (j, w) in lanes.iter().enumerate() {
                if v == w || (i == lane && parents.split_whitespace().any(|p| p == w)) {
                    edges.push((i, j))
                }
            }
        }
        Some(Commit {
            id,
            subject: parts.next()?.into(),
            info: parts.next()?.into(),
            refs: parts.next()?.into(),
            incoming,
            lane,
            edges,
        })
    })
    .collect()
}
#[derive(Clone, PartialEq)]
pub struct Change {
    pub file: String,
    pub staged: bool,
    pub code: char,
}
pub fn changes(dir: &Path) -> std::result::Result<Vec<Change>, String> {
    let raw = git(
        dir,
        &["status", "--porcelain=v1", "-z", "--no-renames", "-uall"],
    )?;
    let mut list = vec![];
    for row in raw.split_terminator('\0') {
        let xy = &row[..2];
        let mut add = |code, staged| {
            list.push(Change {
                file: row[3..].to_string(),
                staged,
                code,
            })
        };
        if xy.contains('U') || matches!(xy, "AA" | "DD") {
            add('U', false);
            continue;
        }
        for (i, c) in xy.chars().enumerate() {
            if c != ' ' && !(i == 0 && c == '?') {
                add(c, i == 0)
            }
        }
    }
    Ok(list)
}
pub fn diff(dir: &Path, c: &Change) -> Result {
    if c.code == '?' {
        let path = dir.join(&c.file);
        if !path
            .symlink_metadata()
            .is_ok_and(|m| m.is_file() && m.len() < 2_000_000)
        {
            return Ok("Preview unavailable".into());
        }
        return std::fs::read_to_string(path).map_err(|e| e.to_string());
    }
    // git apply strips one path component. Respecting diff.noprefix here
    // could stage a different file with matching contents in the parent folder.
    let mut a = vec![
        "diff",
        "--no-color",
        "--src-prefix=a/",
        "--dst-prefix=b/",
        "--no-ext-diff",
        "--no-textconv",
        "--no-renames",
    ];
    if c.staged {
        a.push("--cached")
    }
    a.extend(["--", &c.file]);
    git(dir, &a)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        git(d, &["init", "-b", "main"]).unwrap();
        git(d, &["config", "user.name", "Branchlane test"]).unwrap();
        git(d, &["config", "user.email", "sample@example.org"]).unwrap();
        std::fs::write(
            d.join("sample file"),
            (1..=30).map(|n| format!("line {n}\n")).collect::<String>(),
        )
        .unwrap();
        git(d, &["add", "."]).unwrap();
        git(d, &["commit", "-m", "Initial"]).unwrap();
        dir
    }
    #[test]
    fn partial_staging() {
        let dir = fixture();
        let d = dir.path();
        let path = d.join("sample file");
        let s = std::fs::read_to_string(&path)
            .unwrap()
            .replace("line 2\n", "changed\n")
            .replace("line 28\n", "later\n");
        std::fs::write(path, &s).unwrap();
        let raw = diff(d, &changes(d).unwrap()[0]).unwrap();
        let blocks = hunks(&raw);
        assert_eq!(blocks.len(), 2);
        apply(d, &blocks[1].1, false).unwrap();
        let files = changes(d).unwrap();
        assert_eq!(files.len(), 2);
        let cached = diff(d, &files[0]).unwrap();
        assert!(cached.contains("+later"));
        assert!(!cached.contains("+changed"));
        apply(d, &hunks(&cached)[0].1, true).unwrap();
        assert_eq!(diff(d, &changes(d).unwrap()[0]).unwrap(), raw);
    }
    #[test]
    fn partial_staging_targets_nested_path_with_custom_diff_settings() {
        let dir = fixture();
        let d = dir.path();
        std::fs::create_dir(d.join("towers")).unwrap();
        for file in ["orb", "towers/orb"] {
            std::fs::write(d.join(file), "silver\n").unwrap();
        }
        git(d, &["add", "-A"]).unwrap();
        git(d, &["commit", "-m", "Twin orbs"]).unwrap();
        git(d, &["config", "diff.noprefix", "true"]).unwrap();
        std::fs::write(d.join("towers/orb"), "gold\n").unwrap();
        let change = changes(d).unwrap().remove(0);
        for color in ["never", "always"] {
            git(d, &["config", "color.diff", color]).unwrap();
            let raw = diff(d, &change).unwrap();
            let blocks = hunks(&raw);
            assert_eq!(blocks.len(), 1);
            apply(d, &blocks[0].1, false).unwrap();
            assert_eq!(git(d, &["show", ":orb"]).unwrap(), "silver\n");
            assert_eq!(git(d, &["show", ":towers/orb"]).unwrap(), "gold\n");
            git(d, &["reset", "--", "."]).unwrap();
        }
    }
    #[test]
    fn conflict() {
        let dir = fixture();
        let d = dir.path();
        git(d, &["switch", "-c", "feature"]).unwrap();
        for branch in ["feature", "main"] {
            git(d, &["switch", "--", branch]).unwrap();
            std::fs::write(d.join("sample file"), branch).unwrap();
            git(d, &["commit", "-am", branch]).unwrap();
        }
        assert!(git(d, &["merge", "feature"]).is_err());
        assert_eq!(changes(d).unwrap()[0].code, 'U');
        git(d, &["checkout", "--theirs", "--", "sample file"]).unwrap();
        git(d, &["add", "--", "sample file"]).unwrap();
        git(d, &["commit", "-m", "Resolve"]).unwrap();
        assert!(changes(d).unwrap().is_empty());
        let commits = history(d, 300, "");
        assert_eq!(commits.len(), 4);
        assert_eq!(commits[0].edges.len(), 2);
        assert_eq!(
            std::fs::read_to_string(d.join("sample file")).unwrap(),
            "feature"
        );
    }
}
