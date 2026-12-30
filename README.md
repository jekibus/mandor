# Mandor

A terminal app for managing many [Claude Code](https://code.claude.com) agents from one screen.

You talk to one **leader**. It splits the work between **workers**, checks their results, and reports back. Each worker runs in its own git worktree. Nothing is committed, pushed, or turned into a PR until you approve it.

"Mandor" is Indonesian for foreman.

```
┌ SESSIONS ─────────┬ [MANDOR] [TERM 1 x] [+] ─────────┬[FILE]─[GIT]─[GITHUB]
│ ● store job       │                                  │ ▸ src
│   active          │  Claude Code                     │   Cargo.toml
│ ● login job       │                                  │   README.md
│   needs your      ├ [login.ts x] [DIFF a.ts x] ──────┤
│   answer          │                                  │
│ INBOX (1)         │  Terminal, file, or diff         │
│ LIMITS            │                                  │ [FIND] [REFRESH]
└───────────────────┴──────────────────────────────────┴────────────────────
 [F1 LEADER] [F2 LEFT] [F3 RIGHT] [F4 FIND] [F5 NEW] [F6 INBOX] [F7 WORKER]
```

## Features

- **Leaders and workers:** a leader can work on several projects, with several workers at once.
- **Inbox:** approve or reject new workers, commits, pushes, and PRs one by one, with their diffs. Claude's questions show up here too.
- **Several accounts:** choose the account for each leader and worker, see their usage limits, and move a session when a limit is reached. Mandor never switches accounts without asking.
- **GitHub:** browse open issues and PRs, then send them to the leader to plan, review, or fix. Only you can merge.
- **Files and git:** file tree, diffs, a simple editor, search in file names and contents, a commit graph, and buttons for pull, push, commit, and discard.
- **Plain terminals** in the folder of any session.
- **Mouse first:** every feature has a button you can click. Keys are only shortcuts.

## Requirements

- macOS. Linux is not tested yet, and notifications and project checks only work on macOS.
- A recent stable [Rust](https://rustup.rs) toolchain
- [Claude Code](https://code.claude.com), as `claude` in your `PATH`
- `git`, and the [GitHub CLI](https://cli.github.com) (`gh`), logged in, for issues and PRs

## Getting started

Mandor finds accounts in folders named `~/.claude-<name>`. The default `~/.claude` folder is not used. Create one account folder and log in:

```sh
CLAUDE_CONFIG_DIR=~/.claude-me claude
```

Then install and start Mandor:

```sh
git clone https://github.com/jekibus/mandor.git
cd mandor
cargo install --path .
mandor
```

Pick an account, add a project folder, check which accounts its workers may use, and click `[NEW]`. Then tell the leader what you need.

You can also open sessions directly, without a leader:

```sh
mandor me work     # Claude sessions for ~/.claude-me and ~/.claude-work
mandor job sh:zsh  # one Claude session and one shell
```

## How it stays safe

- Leaders only read your projects. Workers write in their own worktree.
- Commit, push, and GitHub access are blocked for both by the Claude Code sandbox, not just by the prompt. Mandor runs them itself after you approve.
- The content of a commit is locked when it is proposed, so what you approve is what you saw.
- Pushes are never forced.
- Mandor keeps working when you close the terminal or SSH drops. Type `mandor` to come back.
- All sessions and their background programs stop when you quit with `[Y QUIT]`.

The sandbox covers shell commands. MCP servers and hooks run outside it, so workers do not load your personal settings or MCP servers.

Mandor keeps its data in `~/.mandor`: settings, worktrees, unsaved notes, and a trash folder.

## Development

```sh
cargo fmt
cargo clippy --all-targets
cargo test
```

See [REQUIREMENTS.md](REQUIREMENTS.md) for the design and its reasons, [ROADMAP.md](ROADMAP.md) for what is next, and [CHANGELOG.md](CHANGELOG.md) for what changed.

Mandor is an independent project and is not affiliated with Anthropic.

## License

[MIT](LICENSE)
