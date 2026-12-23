//! Cheap, read-only lookups that enrich a session: git branch and Grok's session summary.

use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

/// The repo's git dir: `.git`, or the target of a `.git` file (worktrees, submodules).
fn git_dir(workspace: &Path) -> Option<PathBuf> {
    let git = workspace.join(".git");
    if git.is_dir() {
        return Some(git);
    }
    let content = fs::read_to_string(&git).ok()?;
    let rel = content.trim().strip_prefix("gitdir:")?.trim();
    let p = PathBuf::from(rel);
    Some(if p.is_absolute() {
        p
    } else {
        workspace.join(p)
    })
}

/// Current branch of the repo at `workspace`, by reading `.git/HEAD` directly (no `git` process).
/// `None` on a detached HEAD or outside a repo.
pub fn git_branch(workspace: &Path) -> Option<String> {
    let head = fs::read_to_string(git_dir(workspace)?.join("HEAD")).ok()?;
    head.trim()
        .strip_prefix("ref: refs/heads/")
        .map(str::to_owned)
}

#[derive(Debug, Clone, PartialEq)]
pub struct Repo {
    /// Browsable https URL, credentials stripped.
    pub url: String,
    /// `owner/name` (or just `name`).
    pub name: String,
}

/// `origin` remote of the repo at `workspace`, from `.git/config` (or the worktree's common dir).
pub fn git_origin(workspace: &Path) -> Option<Repo> {
    let dir = git_dir(workspace)?;
    let common = fs::read_to_string(dir.join("commondir"))
        .ok()
        .map(|c| {
            let p = PathBuf::from(c.trim());
            if p.is_absolute() { p } else { dir.join(p) }
        })
        .unwrap_or(dir);
    let config = fs::read_to_string(common.join("config")).ok()?;
    let mut in_origin = false;
    for line in config.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_origin = line == r#"[remote "origin"]"#;
        } else if in_origin
            && let Some((k, v)) = line.split_once('=')
            && k.trim() == "url"
        {
            return parse_remote(v.trim());
        }
    }
    None
}

/// `git@host:owner/name.git`, `ssh://git@host/owner/name`, `https://user:tok@host/owner/name.git`
/// → `https://host/owner/name`.
pub fn parse_remote(url: &str) -> Option<Repo> {
    let (host, path) = if let Some(rest) = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
    {
        rest.split_once('/')?
    } else if let Some(rest) = url.strip_prefix("ssh://") {
        let (h, p) = rest.split_once('/')?;
        (h.split(':').next()?, p)
    } else if let Some((h, p)) = url.split_once(':') {
        if h.contains('/') || url.contains("://") {
            return None; // local path or unsupported scheme (file://, git://…)
        }
        (h, p)
    } else {
        return None;
    };
    let host = host.rsplit('@').next()?;
    let path = path.trim_matches('/').trim_end_matches(".git");
    if host.is_empty() || path.is_empty() {
        return None;
    }
    Some(Repo {
        url: format!("https://{host}/{path}"),
        name: path.to_owned(),
    })
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Usage {
    pub total_tokens: u64,
    /// `costUsdTicks`: 10^10 ticks per USD. Absent on many unified/OAuth sessions.
    pub cost_ticks: u64,
    pub turns: u64,
    pub model: Option<String>,
}

fn json_u64(v: &Value, keys: &[&str]) -> u64 {
    keys.iter()
        .find_map(|k| v.get(*k).and_then(Value::as_u64))
        .unwrap_or(0)
}

fn json_str(v: &Value, keys: &[&str]) -> Option<String> {
    keys.iter()
        .find_map(|k| v.get(*k).and_then(Value::as_str))
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

/// Reads `<session_dir>/usage.json` (`session.*` totals).
pub fn read_usage(session_dir: &Path) -> Option<Usage> {
    let v: Value = serde_json::from_slice(&fs::read(session_dir.join("usage.json")).ok()?).ok()?;
    let s = v.get("session")?;
    let mut cost_ticks = json_u64(s, &["costUsdTicks", "cost_usd_ticks"]);
    if cost_ticks == 0
        && let Some(models) = s.get("modelUsage").and_then(Value::as_object)
    {
        cost_ticks = models
            .values()
            .map(|m| json_u64(m, &["costUsdTicks", "cost_usd_ticks"]))
            .sum();
    }
    Some(Usage {
        total_tokens: json_u64(s, &["totalTokens", "total_tokens"]),
        cost_ticks,
        turns: json_u64(s, &["turnCount", "turn_count"]),
        model: json_str(s, &["primaryModelId", "primary_model_id"]),
    })
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Summary {
    pub model: Option<String>,
    pub effort: Option<String>,
    pub title: Option<String>,
}

fn read_trimmed(path: &Path) -> Option<String> {
    let text = fs::read_to_string(path).ok()?;
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

fn first_line(text: &str) -> Option<String> {
    text.lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .map(str::to_owned)
}

fn last_line(text: &str) -> Option<String> {
    text.lines()
        .map(str::trim)
        .rfind(|l| !l.is_empty())
        .map(str::to_owned)
}

/// Reads session metadata from either layout:
/// - legacy: `summary.json` (`current_model_id`, `reasoning_effort`, `generated_title`)
/// - unified: `grok-session-model`, `grok-session-effort`, `meta.json`
pub fn read_summary(session_dir: &Path) -> Option<Summary> {
    let mut summary = Summary::default();
    if let Ok(raw) = fs::read(session_dir.join("summary.json"))
        && let Ok(v) = serde_json::from_slice::<Value>(&raw)
    {
        summary.model = json_str(&v, &["current_model_id", "currentModelId"]);
        summary.effort = json_str(&v, &["reasoning_effort", "reasoningEffort"]);
        summary.title = json_str(&v, &["generated_title", "generatedTitle"])
            .or_else(|| json_str(&v, &["session_summary", "sessionSummary"]));
    }
    if summary.model.is_none() {
        summary.model =
            read_trimmed(&session_dir.join("grok-session-model")).and_then(|t| first_line(&t));
    }
    if let Some(effort_file) = read_trimmed(&session_dir.join("grok-session-effort")) {
        // Unified effort files are either `high` or two lines: model, then effort.
        if summary.effort.is_none() {
            summary.effort = last_line(&effort_file);
        }
        if summary.model.is_none() {
            let lines: Vec<_> = effort_file
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .collect();
            if lines.len() >= 2 {
                summary.model = Some(lines[0].to_owned());
            }
        }
    }
    if summary.title.is_none()
        && let Ok(raw) = fs::read(session_dir.join("meta.json"))
        && let Ok(v) = serde_json::from_slice::<Value>(&raw)
    {
        summary.title = json_str(&v, &["title", "generated_title"]);
    }
    (summary.model.is_some() || summary.effort.is_some() || summary.title.is_some())
        .then_some(summary)
}

/// Grok names a session group by percent-encoding the cwd (`/` → `%2F`).
pub fn encode_cwd(cwd: &str) -> String {
    let mut out = String::with_capacity(cwd.len() * 2);
    for b in cwd.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// True when `dir` holds files grok-rpc can enrich from.
pub fn looks_like_session_dir(dir: &Path) -> bool {
    [
        "usage.json",
        "summary.json",
        "meta.json",
        "grok-session-model",
    ]
    .iter()
    .any(|name| dir.join(name).exists())
}

fn legacy_session_dir(grok_home: &Path, cwd: &str, session_id: &str) -> Option<PathBuf> {
    if !cwd.is_empty() {
        let dir = grok_home
            .join("sessions")
            .join(encode_cwd(cwd))
            .join(session_id);
        if dir.is_dir() {
            return Some(dir);
        }
    }
    // Long cwds are stored under a slug+hash folder, so fall back to a scan by id.
    let root = grok_home.join("sessions");
    let entries = fs::read_dir(root).ok()?;
    for entry in entries.flatten() {
        let dir = entry.path().join(session_id);
        if dir.is_dir() {
            return Some(dir);
        }
    }
    None
}

/// Session directory for enrichment.
///
/// Legacy hooks pointed `transcriptPath` at `.../sessions/<cwd>/<id>/updates.jsonl`,
/// whose parent is the session dir. Unified hooks point it at the agent transcript
/// (`.../agent-transcripts/<id>/<id>.jsonl`); usage and model then live in
/// `~/.grok/agent-host/sessions/<id>/`.
pub fn resolve_session_dir(
    grok_home: &Path,
    cwd: &str,
    session_id: &str,
    transcript_path: Option<&str>,
) -> Option<PathBuf> {
    if session_id.is_empty() {
        return None;
    }
    if let Some(path) = transcript_path.filter(|p| !p.is_empty())
        && let Some(parent) = Path::new(path).parent()
        && looks_like_session_dir(parent)
    {
        return Some(parent.to_path_buf());
    }
    let unified = grok_home
        .join("agent-host")
        .join("sessions")
        .join(session_id);
    if unified.is_dir() {
        return Some(unified);
    }
    legacy_session_dir(grok_home, cwd, session_id)
}

fn version_from_file(path: &Path) -> Option<String> {
    let v: Value = serde_json::from_slice(&fs::read(path).ok()?).ok()?;
    v.get("version")
        .or_else(|| v.get("grok_version"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

/// Unified installs write `agent-host-version.json` (`2.0.25`). Legacy installs
/// only have `version.json`, which can lag behind the running unified build.
pub fn grok_version(grok_home: &Path) -> Option<String> {
    version_from_file(&grok_home.join("agent-host-version.json"))
        .or_else(|| version_from_file(&grok_home.join("agent-host/models_cache.json")))
        .or_else(|| version_from_file(&grok_home.join("version.json")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_cwd_like_grok() {
        assert_eq!(
            encode_cwd("/home/latte/Documents/grok-build-rpc"),
            "%2Fhome%2Flatte%2FDocuments%2Fgrok-build-rpc"
        );
    }

    #[test]
    fn parses_remotes() {
        let r = |u| parse_remote(u).map(|r| (r.url, r.name));
        let gh = Some(("https://github.com/o/n".to_string(), "o/n".to_string()));
        assert_eq!(r("git@github.com:o/n.git"), gh);
        assert_eq!(r("ssh://git@github.com:22/o/n.git"), gh);
        assert_eq!(r("https://user:token@github.com/o/n.git"), gh);
        assert_eq!(r("https://github.com/o/n/"), gh);
        assert_eq!(r("/srv/git/repo.git"), None);
        assert_eq!(r("file:///srv/repo"), None);
    }

    #[test]
    fn reads_usage_fixture_shape() {
        let dir = std::env::temp_dir().join(format!("grok-rpc-usage-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("usage.json"),
            r#"{"session":{"totalTokens":61005,"costUsdTicks":202497200,"turnCount":2}}"#,
        )
        .unwrap();
        assert_eq!(
            read_usage(&dir),
            Some(Usage {
                total_tokens: 61005,
                cost_ticks: 202497200,
                turns: 2,
                model: None,
            })
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn reads_unified_session_files() {
        let dir = std::env::temp_dir().join(format!("grok-rpc-unified-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("usage.json"),
            r#"{"session":{"totalTokens":416711,"turnCount":1,"primaryModelId":"grok-4.7"}}"#,
        )
        .unwrap();
        fs::write(dir.join("grok-session-model"), "grok-4.7\n").unwrap();
        fs::write(dir.join("grok-session-effort"), "grok-4.7\nhigh\n").unwrap();
        fs::write(
            dir.join("meta.json"),
            r#"{"title":"Fix Grok RPC After Unified Channel Migration"}"#,
        )
        .unwrap();
        assert_eq!(
            read_usage(&dir),
            Some(Usage {
                total_tokens: 416711,
                cost_ticks: 0,
                turns: 1,
                model: Some("grok-4.7".into()),
            })
        );
        assert_eq!(
            read_summary(&dir),
            Some(Summary {
                model: Some("grok-4.7".into()),
                effort: Some("high".into()),
                title: Some("Fix Grok RPC After Unified Channel Migration".into()),
            })
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn resolves_unified_transcript_to_agent_host_session() {
        let home = std::env::temp_dir().join(format!("grok-rpc-home-{}", std::process::id()));
        let _ = fs::remove_dir_all(&home);
        let sid = "864802dc-156d-4875-82e1-004f22ca2a60";
        let session = home.join("agent-host/sessions").join(sid);
        fs::create_dir_all(&session).unwrap();
        fs::write(
            session.join("usage.json"),
            r#"{"session":{"totalTokens":1}}"#,
        )
        .unwrap();
        let transcript = home
            .join("agent-host/projects/demo/agent-transcripts")
            .join(sid)
            .join(format!("{sid}.jsonl"));
        fs::create_dir_all(transcript.parent().unwrap()).unwrap();
        fs::write(&transcript, "{}\n").unwrap();
        assert_eq!(
            resolve_session_dir(
                &home,
                "/home/latte/Projects/grok-build-rpc",
                sid,
                transcript.to_str()
            )
            .as_deref(),
            Some(session.as_path())
        );
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn prefers_unified_agent_host_version() {
        let home = std::env::temp_dir().join(format!("grok-rpc-ver-{}", std::process::id()));
        let _ = fs::remove_dir_all(&home);
        fs::create_dir_all(&home).unwrap();
        fs::write(home.join("version.json"), r#"{"version":"1.0.104"}"#).unwrap();
        assert_eq!(grok_version(&home).as_deref(), Some("1.0.104"));
        fs::write(
            home.join("agent-host-version.json"),
            r#"{"version":"2.0.25"}"#,
        )
        .unwrap();
        assert_eq!(grok_version(&home).as_deref(), Some("2.0.25"));
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn keeps_legacy_transcript_parent() {
        let home = std::env::temp_dir().join(format!("grok-rpc-legacy-{}", std::process::id()));
        let _ = fs::remove_dir_all(&home);
        let sid = "01a197b2-a078-7f83-9cd2-1ac8bae6e13e";
        let session = home
            .join("sessions")
            .join(encode_cwd("/tmp/proj"))
            .join(sid);
        fs::create_dir_all(&session).unwrap();
        fs::write(
            session.join("summary.json"),
            r#"{"current_model_id":"grok-4.7"}"#,
        )
        .unwrap();
        let transcript = session.join("updates.jsonl");
        fs::write(&transcript, "{}\n").unwrap();
        assert_eq!(
            resolve_session_dir(&home, "/tmp/proj", sid, transcript.to_str()).as_deref(),
            Some(session.as_path())
        );
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn reads_branch_from_head() {
        // Self-contained: CI checks tags out with a detached HEAD, so don't use this repo.
        let dir = std::env::temp_dir().join(format!("grok-rpc-git-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let repo = dir.join("repo");
        fs::create_dir_all(repo.join(".git")).unwrap();

        fs::write(repo.join(".git/HEAD"), "ref: refs/heads/feature/x\n").unwrap();
        assert_eq!(git_branch(&repo).as_deref(), Some("feature/x"));

        fs::write(
            repo.join(".git/HEAD"),
            "0f9c261aa0b1c2d3e4f5a6b7c8d9e0f1a2b3c4d5\n",
        )
        .unwrap();
        assert_eq!(git_branch(&repo), None, "detached HEAD has no branch");

        // Worktree: `.git` is a file pointing at the real git dir.
        let wt = dir.join("wt");
        let wt_git = dir.join("wt-gitdir");
        fs::create_dir_all(&wt).unwrap();
        fs::create_dir_all(&wt_git).unwrap();
        fs::write(wt.join(".git"), format!("gitdir: {}\n", wt_git.display())).unwrap();
        fs::write(wt_git.join("HEAD"), "ref: refs/heads/main\n").unwrap();
        assert_eq!(git_branch(&wt).as_deref(), Some("main"));

        assert_eq!(git_branch(&dir.join("not-a-repo")), None);
        let _ = fs::remove_dir_all(&dir);
    }
}
