use serde::Deserialize;
use std::io::{self, Read};
use std::path::Path;
use std::process::Command;

#[derive(Deserialize)]
struct StatusInput {
    model: Model,
    workspace: Workspace,
}

#[derive(Deserialize)]
struct Model {
    display_name: String,
}

#[derive(Deserialize)]
struct Workspace {
    current_dir: String,
    project_dir: String,
}

struct JjInfo {
    change_id_prefix: String,  // Shortest unique prefix (e.g., "q")
    change_id_rest: String,    // Remaining chars (e.g., "utuqkpu")
    description: String,
    added: u64,                // Lines added
    removed: u64,              // Lines removed
}

struct GitInfo {
    branch: String,
    commit_short: String,      // Short commit hash (7 chars)
    added: u64,
    removed: u64,
    dirty: bool,               // Uncommitted changes in working tree
}

// ANSI color codes - soft palette that won't fatigue eyes
mod color {
    pub const RESET: &str = "\x1b[0m";

    // Model colors - subtle gray, just informational
    pub const MODEL: &str = "\x1b[38;5;245m";   // Gray - unobtrusive

    // Content colors
    pub const PATH: &str = "\x1b[1;36m";        // Bold cyan for project path
    pub const CHANGE_UNIQUE: &str = "\x1b[1;38;5;183m"; // Bold purple for unique prefix (like jj)
    pub const CHANGE_REST: &str = "\x1b[1;38;5;245m";   // Bold gray for rest of change ID
    pub const MUTED: &str = "\x1b[38;5;245m";   // Gray for secondary info

    // Diff stats colors (standard ANSI like starship)
    pub const GREEN: &str = "\x1b[1;32m";  // Bold green for additions
    pub const RED: &str = "\x1b[1;31m";    // Bold red for deletions
}

fn get_jj_info(project_dir: &str) -> Option<JjInfo> {
    // Get change ID, description, and diff stats in one call
    let output = Command::new("jj")
        .args([
            "log", "-r", "@", "--no-graph", "-T",
            concat!(
                r#"change_id.shortest() ++ "\n""#,
                r#" ++ change_id.short(8) ++ "\n""#,
                r#" ++ description.first_line() ++ "\n""#,
                r#" ++ self.diff().stat().total_added() ++ "\n""#,
                r#" ++ self.diff().stat().total_removed()"#,
            )
        ])
        .current_dir(project_dir)
        .output()
        .ok()?;

    if !output.status.success() {
        return None;
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut lines = stdout.lines();

    let prefix = lines.next()?.trim().to_string();
    let full_short = lines.next()?.trim().to_string();
    let description = lines.next().unwrap_or("").trim().to_string();
    let added: u64 = lines.next()?.trim().parse().unwrap_or(0);
    let removed: u64 = lines.next()?.trim().parse().unwrap_or(0);

    // Split the full short ID: prefix is colored, rest is grayed
    let rest = full_short.strip_prefix(&prefix).unwrap_or("").to_string();

    Some(JjInfo {
        change_id_prefix: prefix,
        change_id_rest: rest,
        description,
        added,
        removed,
    })
}

fn is_jj_repo(project_dir: &str) -> bool {
    Path::new(project_dir).join(".jj").is_dir()
}

fn get_git_info(project_dir: &str) -> Option<GitInfo> {
    // Get current branch name
    let branch_output = Command::new("git")
        .args(["rev-parse", "--abbrev-ref", "HEAD"])
        .current_dir(project_dir)
        .output()
        .ok()?;

    if !branch_output.status.success() {
        return None;
    }

    let branch = String::from_utf8_lossy(&branch_output.stdout)
        .trim()
        .to_string();

    // Get short commit hash
    let commit_output = Command::new("git")
        .args(["rev-parse", "--short=7", "HEAD"])
        .current_dir(project_dir)
        .output()
        .ok()?;

    let commit_short = if commit_output.status.success() {
        String::from_utf8_lossy(&commit_output.stdout)
            .trim()
            .to_string()
    } else {
        String::new()
    };

    // Check if working tree is dirty
    let status_output = Command::new("git")
        .args(["status", "--porcelain"])
        .current_dir(project_dir)
        .output()
        .ok()?;

    let dirty = !String::from_utf8_lossy(&status_output.stdout)
        .trim()
        .is_empty();

    // Get diff stats (staged + unstaged vs HEAD)
    let diff_output = Command::new("git")
        .args(["diff", "--shortstat", "HEAD"])
        .current_dir(project_dir)
        .output()
        .ok()?;

    let diff_str = String::from_utf8_lossy(&diff_output.stdout);
    let (added, removed) = parse_git_diff_stats(&diff_str);

    Some(GitInfo {
        branch,
        commit_short,
        added,
        removed,
        dirty,
    })
}

fn parse_git_diff_stats(s: &str) -> (u64, u64) {
    // Parse: " 3 files changed, 10 insertions(+), 5 deletions(-)"
    let mut added = 0u64;
    let mut removed = 0u64;

    for part in s.split(',') {
        let part = part.trim();
        if part.contains("insertion") {
            if let Some(num) = part.split_whitespace().next() {
                added = num.parse().unwrap_or(0);
            }
        } else if part.contains("deletion") {
            if let Some(num) = part.split_whitespace().next() {
                removed = num.parse().unwrap_or(0);
            }
        }
    }

    (added, removed)
}

fn model_color() -> &'static str {
    color::MODEL
}

fn truncate(s: &str, max_len: usize) -> String {
    if s.chars().count() <= max_len {
        s.to_string()
    } else {
        let truncated: String = s.chars().take(max_len - 1).collect();
        format!("{}…", truncated.trim_end())
    }
}

fn get_relative_path(current_dir: &str, project_dir: &str) -> String {
    Path::new(current_dir)
        .strip_prefix(project_dir)
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|_| current_dir.to_string())
}

fn get_project_name(project_dir: &str) -> &str {
    Path::new(project_dir)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(project_dir)
}

fn main() {
    let mut input = String::new();
    if io::stdin().read_to_string(&mut input).is_err() {
        return;
    }

    let status: StatusInput = match serde_json::from_str(&input) {
        Ok(s) => s,
        Err(_) => return,
    };

    let model_col = model_color();
    let model_name = status.model.display_name.to_lowercase();
    let project = get_project_name(&status.workspace.project_dir);
    let rel_path = get_relative_path(&status.workspace.current_dir, &status.workspace.project_dir);

    // Format: model  project/path  @change description
    //         ^color ^bright       ^gold   ^dim

    // Truncate deep paths: project/…/last/two
    let path_part = if rel_path.is_empty() {
        project.to_string()
    } else {
        let parts: Vec<&str> = rel_path.split('/').collect();
        if parts.len() <= 2 {
            // Short path: show full
            format!("{}/{}", project, rel_path)
        } else {
            // Deep path: project/…/last/two
            let last_two = &parts[parts.len() - 2..];
            format!("{}/…/{}", project, last_two.join("/"))
        }
    };

    // Use jj if it's a jj repo, otherwise fall back to git
    let vcs_part = if is_jj_repo(&status.workspace.project_dir) {
        get_jj_info(&status.workspace.project_dir)
            .map(|jj| {
                // Change ID: purple unique prefix + bold gray rest
                let change_id = format!(
                    "{}{}{}{}{}{}",
                    color::CHANGE_UNIQUE, jj.change_id_prefix, color::RESET,
                    color::CHANGE_REST, jj.change_id_rest, color::RESET,
                );

                // Diff stats: +N green, -M red (only if > 0)
                let mut stats = Vec::new();
                if jj.added > 0 {
                    stats.push(format!("{}+{}{}", color::GREEN, jj.added, color::RESET));
                }
                if jj.removed > 0 {
                    stats.push(format!("{}-{}{}", color::RED, jj.removed, color::RESET));
                }
                let stats_str = if stats.is_empty() {
                    String::new()
                } else {
                    format!(" {}", stats.join(" "))
                };

                let is_empty = jj.added == 0 && jj.removed == 0;

                // Dirty indicator [!] if there are changes
                let dirty = if !is_empty {
                    format!(" {}[!]{}", color::RED, color::RESET)
                } else {
                    String::new()
                };

                // Description or empty/no-description indicators (like jj)
                let desc = if is_empty && jj.description.is_empty() {
                    format!(" {}(empty) (no description set){}", color::GREEN, color::RESET)
                } else if is_empty {
                    let truncated = truncate(&jj.description, 40);
                    format!(
                        " {}(empty){} {}{}{}",
                        color::GREEN, color::RESET,
                        color::MUTED, truncated, color::RESET
                    )
                } else if jj.description.is_empty() {
                    format!(" {}(no description set){}", color::GREEN, color::RESET)
                } else {
                    let truncated = truncate(&jj.description, 40);
                    format!(" {}{}{}", color::MUTED, truncated, color::RESET)
                };

                format!("  {}{}{}{}", change_id, stats_str, dirty, desc)
            })
            .unwrap_or_default()
    } else {
        // Git repo (not jj)
        get_git_info(&status.workspace.project_dir)
            .map(|git| {
                // Branch: purple (like jj unique prefix)
                let branch_part = format!(
                    "{}{}{}",
                    color::CHANGE_UNIQUE, git.branch, color::RESET,
                );

                // Commit hash: gray (like jj rest)
                let commit_part = if git.commit_short.is_empty() {
                    String::new()
                } else {
                    format!(
                        " {}{}{}",
                        color::CHANGE_REST, git.commit_short, color::RESET,
                    )
                };

                // Diff stats: +N green, -M red (only if > 0)
                let mut stats = Vec::new();
                if git.added > 0 {
                    stats.push(format!("{}+{}{}", color::GREEN, git.added, color::RESET));
                }
                if git.removed > 0 {
                    stats.push(format!("{}-{}{}", color::RED, git.removed, color::RESET));
                }
                let stats_str = if stats.is_empty() {
                    String::new()
                } else {
                    format!(" {}", stats.join(" "))
                };

                // Dirty indicator [!] if there are uncommitted changes
                let dirty = if git.dirty {
                    format!(" {}[!]{}", color::RED, color::RESET)
                } else {
                    String::new()
                };

                format!("  {}{}{}{}", branch_part, commit_part, stats_str, dirty)
            })
            .unwrap_or_default()
    };

    // Two-space gap between sections for visual breathing room
    println!(
        "{}{}{}  {}{}{}{}",
        model_col, model_name, color::RESET,
        color::PATH, path_part, color::RESET,
        vcs_part
    );
}
