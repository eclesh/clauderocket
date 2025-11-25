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

fn format_diff_stats(added: u64, removed: u64) -> String {
    let mut stats = Vec::new();
    if added > 0 {
        stats.push(format!("{}+{}{}", color::GREEN, added, color::RESET));
    }
    if removed > 0 {
        stats.push(format!("{}-{}{}", color::RED, removed, color::RESET));
    }
    if stats.is_empty() {
        String::new()
    } else {
        format!(" {}", stats.join(" "))
    }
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
        .map_or_else(|_| current_dir.to_string(), |p| p.to_string_lossy().to_string())
}

fn get_project_name(project_dir: &str) -> &str {
    Path::new(project_dir)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(project_dir)
}

fn main() {
    let mut input = String::new();
    if let Err(e) = io::stdin().read_to_string(&mut input) {
        eprintln!("clauderocket: failed to read stdin: {e}");
        return;
    }

    let status: StatusInput = match serde_json::from_str(&input) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("clauderocket: invalid JSON input: {e}");
            return;
        }
    };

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
            format!("{project}/{rel_path}")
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

                let stats_str = format_diff_stats(jj.added, jj.removed);
                let is_empty = jj.added == 0 && jj.removed == 0;

                // Dirty indicator [!] if there are changes
                let dirty = if is_empty {
                    String::new()
                } else {
                    format!(" {}[!]{}", color::RED, color::RESET)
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

                format!("  {change_id}{stats_str}{dirty}{desc}")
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

                let stats_str = format_diff_stats(git.added, git.removed);

                // Dirty indicator [!] if there are uncommitted changes
                let dirty = if git.dirty {
                    format!(" {}[!]{}", color::RED, color::RESET)
                } else {
                    String::new()
                };

                format!("  {branch_part}{commit_part}{stats_str}{dirty}")
            })
            .unwrap_or_default()
    };

    // Two-space gap between sections for visual breathing room
    println!(
        "{}{}{}  {}{}{}{}",
        color::MODEL, model_name, color::RESET,
        color::PATH, path_part, color::RESET,
        vcs_part
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_truncate_short_string() {
        assert_eq!(truncate("hello", 10), "hello");
    }

    #[test]
    fn test_truncate_exact_length() {
        assert_eq!(truncate("hello", 5), "hello");
    }

    #[test]
    fn test_truncate_long_string() {
        assert_eq!(truncate("hello world", 6), "hello…");
    }

    #[test]
    fn test_truncate_trims_trailing_space() {
        assert_eq!(truncate("hello world", 7), "hello…");
    }

    #[test]
    fn test_truncate_unicode() {
        // Ensure we count chars, not bytes
        assert_eq!(truncate("héllo", 10), "héllo");
        assert_eq!(truncate("héllo wörld", 6), "héllo…");
    }

    #[test]
    fn test_parse_git_diff_stats_full() {
        let input = " 3 files changed, 10 insertions(+), 5 deletions(-)";
        assert_eq!(parse_git_diff_stats(input), (10, 5));
    }

    #[test]
    fn test_parse_git_diff_stats_insertions_only() {
        let input = " 1 file changed, 42 insertions(+)";
        assert_eq!(parse_git_diff_stats(input), (42, 0));
    }

    #[test]
    fn test_parse_git_diff_stats_deletions_only() {
        let input = " 2 files changed, 7 deletions(-)";
        assert_eq!(parse_git_diff_stats(input), (0, 7));
    }

    #[test]
    fn test_parse_git_diff_stats_empty() {
        assert_eq!(parse_git_diff_stats(""), (0, 0));
    }

    #[test]
    fn test_get_relative_path_subdir() {
        assert_eq!(get_relative_path("/a/b/c", "/a/b"), "c");
    }

    #[test]
    fn test_get_relative_path_nested() {
        assert_eq!(get_relative_path("/a/b/c/d/e", "/a/b"), "c/d/e");
    }

    #[test]
    fn test_get_relative_path_same() {
        assert_eq!(get_relative_path("/a/b", "/a/b"), "");
    }

    #[test]
    fn test_get_relative_path_no_common_prefix() {
        assert_eq!(get_relative_path("/x/y", "/a/b"), "/x/y");
    }

    #[test]
    fn test_get_project_name() {
        assert_eq!(get_project_name("/home/user/myproject"), "myproject");
    }

    #[test]
    fn test_get_project_name_trailing_slash() {
        // Path::file_name returns None for paths ending in /
        // but our input shouldn't have trailing slashes
        assert_eq!(get_project_name("/home/user/project"), "project");
    }

    #[test]
    fn test_get_project_name_root() {
        assert_eq!(get_project_name("/"), "/");
    }

    #[test]
    fn test_format_diff_stats_both() {
        let result = format_diff_stats(10, 5);
        assert!(result.contains("+10"));
        assert!(result.contains("-5"));
    }

    #[test]
    fn test_format_diff_stats_additions_only() {
        let result = format_diff_stats(10, 0);
        assert!(result.contains("+10"));
        assert!(!result.contains("-"));
    }

    #[test]
    fn test_format_diff_stats_deletions_only() {
        let result = format_diff_stats(0, 5);
        assert!(!result.contains("+"));
        assert!(result.contains("-5"));
    }

    #[test]
    fn test_format_diff_stats_empty() {
        assert_eq!(format_diff_stats(0, 0), "");
    }
}
