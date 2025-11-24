# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Project Overview

clauderocket is a Rust CLI tool that generates a custom status line for Claude Code. It reads JSON input from stdin containing model and workspace information, then outputs a formatted status line with:
- Model name (gray)
- Project path with smart truncation (cyan)
- jj (Jujutsu) change info: change ID with unique prefix highlighting, diff stats (+/-), dirty indicator, and commit description

## Build Commands

```bash
cargo build --release    # Build optimized binary
cargo build              # Debug build
cargo run                # Build and run (expects JSON on stdin)
```

## Architecture

Single-file application (`src/main.rs`) with:
- **Input**: JSON via stdin with `StatusInput` struct (model display_name, workspace current_dir/project_dir)
- **Output**: ANSI-colored status line to stdout
- **jj integration**: Calls `jj log` to get change ID, description, and diff stats for the current working copy (@)

Key functions:
- `get_jj_info()` - Runs jj command to fetch change metadata
- `get_relative_path()` / `get_project_name()` - Path handling for display
- `truncate()` - Smart string truncation with ellipsis

## Testing Locally

Pipe test JSON to the binary:
```bash
echo '{"model":{"display_name":"Opus"},"workspace":{"current_dir":"/path/to/project","project_dir":"/path/to/project"}}' | ./target/release/clauderocket
```
