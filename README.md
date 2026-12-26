# Git GUI Client

A GitKraken-style Git GUI built with **Tauri 2**, **React + TypeScript**, and a hybrid Rust git backend (`git2`/libgit2 for reads, the `git` CLI for mutations).

![stack](https://img.shields.io/badge/Tauri-2.x-ffc131) ![react](https://img.shields.io/badge/React-18-61dafb) ![rust](https://img.shields.io/badge/Rust-git2%20%2B%20CLI-orange)

## Features

- **Commit history table** — lane-based commit graph (merge-aware), author, relative dates, and branch/tag/HEAD badges on each commit
- **Older history access** — load older commits in batches from the history view
- **Commit actions** — cherry-pick or revert a commit from its history row
- **Reset to commit** — move the current branch to a selected commit using soft, mixed, or hard reset
- **Commit details** — full message, author/committer info, per-file stats (`+/-`), click a file to see its diff
- **File history and blame** — inspect a file's commit history and line-by-line authorship from its diff view
- **Safe change discard** — discard selected unstaged files or individual tracked hunks, with confirmation
- **Ignore files** — add untracked paths to `.gitignore`, or stop tracking a modified file while preserving its local copy
- **Stash management** — stash all changes, staged changes, or selected files; choose whether to include untracked files, then list, apply, pop, or drop stashes
- **Branches panel** — create/delete local and remote branches, per-branch dropdown menu to switch branches (remote branches automatically create a local tracking branch)
- **Worktree management** — create linked worktrees from a branch or commit, open them in a tab, and safely remove clean worktrees
- **Reflog recovery** — inspect recent HEAD history and create a recovery branch at any recorded commit
- **Branch comparison** — compare local or remote branches by ahead/behind commit counts and unique commit lists
- **Git bisect** — start from a known-good commit, mark tested candidates, and reset to the original branch
- **Submodule management** — inspect submodule status and initialize or update the recorded revision
- **Commit search** — search all refs by message, author, date range, or changed file
- **Configurable pull** — choose merge, rebase, or fast-forward-only and optionally pull from a selected remote branch
- **Review links** — open GitHub pull-request comparison or configured GitLab merge-request creation pages for the current branch
- **Remotes and upstreams** — add/edit/remove remotes, choose a remote for fetch/push, and set or clear a local branch's upstream
- **Remote safety options** — toggle stale-branch pruning on fetch and lease-guarded force-push behavior per repository
- **Tags panel** — create tags on the selected commit (or `HEAD` when none is selected), delete tags, push all local tags to the selected remote, and click a tag to jump to the tagged commit in history
- **Changes panel** — staged / unstaged / untracked grouping with per-file and stage-all/unstage-all actions; stage or unstage individual diff hunks
- **Diff view** — Monaco editor with syntax highlighting, split/inline toggle, staged vs. unstaged vs. commit diffs, binary-file detection
- **Commit controls** — commit message box with amend support (`Ctrl+Enter` to commit), staged-file counter
- **GitLab project browser** — browse projects accessible to a configured self-hosted GitLab account and clone them directly into a new tab
- **GitLab CI pipelines** — for repositories on the configured GitLab server, a Pipelines tab lists pipelines and their jobs with live statuses and follows the log of the running job in real time (the API token needs the `read_api` scope)
- **GitHub repository browser** — browse and clone repositories accessible to a configured GitHub account; PATs are stored in the OS keyring and used for HTTPS remote operations
- **Repository initialization** — create a repository in an empty directory, optionally with an initial README commit
- Auto-refresh every 5s so external `git` operations show up live

## Tech stack

| Layer    | Tech                                                        |
| -------- | ----------------------------------------------------------- |
| Shell    | Tauri 2 (Rust)                                              |
| Git read | [`git2`](https://github.com/rust-lang/git2-rs) (libgit2)   |
| Git write| `git` CLI subprocess (hooks, aliases and edge cases intact) |
| Frontend | React 18, TypeScript, Vite 5                                |
| Diff     | Monaco Editor (`@monaco-editor/react`)                      |

## Project structure

```
├── src/                      # React frontend
│   ├── api.ts                # TypeScript types + Tauri invoke wrappers
│   ├── monaco.ts             # Monaco editor + web-worker setup
│   ├── App.tsx               # Layout & state
│   └── components/           # Header, Sidebar panels, CommitList (graph),
│                             # DiffView, CommitDetails, CommitBox, Welcome
└── src-tauri/
    ├── src/lib.rs            # Tauri commands (invoke handlers)
    └── src/git/
        ├── mod.rs            # Read ops: status, log, branches, tags, diffs
        └── cli.rs            # Mutations via git CLI: stage, commit, checkout…
```

## Getting started

Prerequisites: Rust (≥ 1.77), Node.js (≥ 20.19), `git`, and the Tauri system dependencies for your OS (see <https://v2.tauri.app/start/prerequisites/>).

```bash
npm install
npm run tauri dev        # starts vite + builds & launches the app
```

Production build:

```bash
npm run tauri build      # outputs bundles in src-tauri/target/release/bundle
```

## Scripts

| Command              | Description                     |
| -------------------- | ------------------------------- |
| `npm run dev`        | Vite dev server only            |
| `npm run build`      | Type-check + production build   |
| `npm run tauri dev`  | Full desktop dev loop           |
| `npm run tauri build`| Release bundles                 |

## Git MCP server

The [standalone Git MCP server](git-mcp/README.md) lets a local MCP host inspect a selected repository over stdio with the desktop app closed.
