# Git GUI MCP server

`git-gui-mcp` is a standalone, read-only MCP server for local Git repositories. The MCP client starts the executable over stdio. The desktop app can stay closed.

## Build and connect

Install Rust 1.89 or newer and a C compiler for libgit2. From the repository root, run

```sh
cargo build --release --locked --manifest-path git-mcp/Cargo.toml
```

For MCP hosts that use an `mcpServers` JSON configuration, add this entry and replace both paths. On Windows, use the `git-gui-mcp.exe` executable.

```json
{
  "mcpServers": {
    "local-git": {
      "command": "/absolute/path/to/git-gui-client/git-mcp/target/release/git-gui-mcp",
      "args": ["--repo", "/absolute/path/to/repository"]
    }
  }
}
```

Each server process is scoped to the repository selected by `--repo`. Supply the root of a normal or linked worktree, or the directory of a bare repository. To make several repositories available, add a separate config entry for each.

To try the tools interactively from the repository root, run the [MCP Inspector](https://modelcontextprotocol.io/docs/tools/inspector).

```sh
npx @modelcontextprotocol/inspector ./git-mcp/target/release/git-gui-mcp --repo "$PWD"
```

## Tools

| Tool | Arguments | Result |
| --- | --- | --- |
| `git_status` | Optional `limit` | Branch, HEAD, repository state, and staged, unstaged, conflicted, or untracked paths. |
| `git_branches` | Optional `limit` | Local and remote-tracking branches already present in the repository. |
| `git_log` | Optional `revision` (defaults to `HEAD`) and `limit` | Commit IDs, subjects, and timestamps reachable from the revision. |
| `git_compare_branches` | `base`, `target` | Ahead and behind counts for the target relative to the base, plus both resolved commit IDs. |
| `git_diff` | `base`, `target` | Unified patch between two committed trees, capped at 32 KiB before UTF-8 conversion. Blobs over 1 MiB are treated as binary. |

The default list limit is 20 and the maximum is 100. List and patch results include a `truncated` flag. Give `base`, `target`, and `revision` as a branch, tag, or commit.

Select repositories you trust and are comfortable exposing to the connected AI host. Tool results can include private filenames, commit subjects, and source code. This server uses libgit2 for local inspection and performs no Git writes or remote operations.
