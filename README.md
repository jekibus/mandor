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
- **Several accounts:** choose the account for each leader and worker, see their usage limits, and move a leader with its workers to another account with `[ACCOUNT]`. Mandor never switches accounts without asking.
- **GitHub:** browse open issues and PRs, then send them to the leader to plan, review, or fix. Leaders can propose issues, edits, comments, reviews, and releases, which you approve first. Only you can merge, and `[NEW PR]` makes a PR between any two branches.
- **Files and git:** file tree, diffs, a simple editor, search in file names and contents, a commit graph, and buttons for pull, push, commit, and discard.
- **Plain terminals** in the folder of any session.
- **Mouse first:** every feature has a button you can click. Keys are only shortcuts.
- **Run:** leaders start your dev server, database, or tests with commands you approved. `RUN` in `[DETAILS]` does the same with one click.

## Requirements

- macOS, or Linux such as Ubuntu (also in WSL 2). Notifications, keeping the computer awake, and opening images only work on macOS, or from Linux on the Mac that shows it with `mandor remote`.
- On Linux: `sudo apt install bubblewrap socat`, for the sandbox
- [Claude Code](https://code.claude.com), as `claude` in your `PATH`
- `git`, and the [GitHub CLI](https://cli.github.com) (`gh`), logged in, for issues and PRs

## Getting started

Mandor finds accounts in folders named `~/.claude-<name>`. The default `~/.claude` folder is not used. Create one account folder and log in:

```sh
CLAUDE_CONFIG_DIR=~/.claude-me claude
```

Then install and start Mandor:

```sh
# Linux (Intel or AMD)
curl -fsSL https://raw.githubusercontent.com/jekibus/mandor/main/install.sh | sh

# macOS, with Rust from https://rustup.rs
cargo install --git https://github.com/jekibus/mandor

mandor
```

Run the same command again to update. On Linux it needs no administrator rights or Rust, and puts `mandor` in `~/.local/bin`.

Ubuntu 24.04 and newer may refuse the sandbox with "setting up uid map: Permission denied" (not in WSL). Claude Code [describes the fix](https://code.claude.com/docs/en/sandbox-troubleshooting).

Pick an account, add a project folder, check which accounts its workers may use, and click `[NEW]`. Then tell the leader what you need. `[ACCOUNTS]` in `[DETAILS]` changes the worker accounts later.

You can also open sessions directly, without a leader:

```sh
mandor me work     # Claude sessions for ~/.claude-me and ~/.claude-work
mandor job sh:zsh  # one Claude session and one shell
```

## Mandor on another computer

Install Mandor there too (Ubuntu, or Ubuntu in WSL on Windows), and make sure `ssh` reaches it. Then:

```sh
mandor remote ana@192.168.1.20   # the first time
mandor remote                    # after that
```

On a new computer, click `[TERMINAL]` on the start screen to install programs and log in. No separate `ssh` is needed. Text you copy there goes to the clipboard here, and notifications come to this Mac, as long as the window is open. Click an image or PDF there to open it on this Mac. The copy here is deleted after a day.

Let agents save screenshots in a `screenshots` or `backup` folder in the project: `[FILE]` lists the images in it even if git ignores the folder.

This window shows Mandor from there, next to the one with your local Mandor. Work there goes on when you close it or lose the connection, and it connects again by itself, also after that computer restarts. `[REMOTE]` in the bottom row opens it in a new window (Terminal, iTerm, and Ghostty), or stops everything there and locks its vault.

Can only this computer reach a site, for example through a VPN? Let the agents there use it, for as long as that window is open:

```sh
mandor remote share 192.168.1.5:8000   # shows the port on 127.0.0.1 there
mandor remote share off 192.168.1.5:8000   # only this one; without a site: all
```

Or use `[SHARE]` in `[REMOTE]`. With a vault, only programs that run in it can use the site.

## News on your phone

`[PHONE]` in the bottom row connects a Telegram bot. Make one with [@BotFather](https://t.me/BotFather), paste its token, then click `[CONNECT]` next to a project, scan the code, and pick a group. While you are away, that group hears how many approvals and questions wait.

With `[BUTTONS ON]` the group also gets titles, tasks, plans, and questions. You can then approve commits and new workers, start a plan or send it back, reject anything, and answer Claude's questions there. With `[COMMANDS ON]` you can also approve new commands; turn on two-step verification in Telegram first. Pushes and PRs still need the computer. `[PAUSE]` stops the messages until you leave. Everybody in the group and Telegram can read these messages, but only you can press the buttons. Use another bot on each computer.

## A shared computer (Linux)

If others can get into the computer, keep your logins and projects in an encrypted vault. Install the helper as root once, then create the vault:

```sh
sudo apt install cryptsetup-bin
sudo ~/.local/bin/mandor vault install "$USER"   # again after an update that changes it
mandor vault create
```

From then on `mandor` asks for the password, and everything in Mandor uses the vault as its home folder (`/vault/<you>`). So log in to Claude Code and `gh` in a terminal inside Mandor, for example `mandor sh:bash`. Accounts and projects from before stay outside.

- `mandor lock` stops all sessions and locks the vault, also over SSH.
- It also locks when you quit, and after 1 hour in which nothing works and you type or click nothing, even if a window still shows Mandor. `MANDOR_LOCK_MINUTES=30 mandor` sets another limit.
- Without the password nobody can open it, you included. Push your work.
- While it is open, an administrator of the computer can still get in.

## How it stays safe

- Leaders only read your projects. Workers write in their own worktree.
- Commit, push, and GitHub access are blocked for both by the Claude Code sandbox, not just by the prompt. Mandor runs them itself after you approve.
- The content of a commit is locked when it is proposed, so what you approve is what you saw.
- Files with logins (GitHub, Claude, SSH) cannot be read by leaders and workers.
- Pushes are never forced.
- Mandor keeps working when you close the terminal or SSH drops. Type `mandor` to come back.
- All sessions and their background programs stop when you quit with `[Y QUIT]`.

The sandbox covers shell commands. MCP servers and hooks run outside it, so workers do not load your personal settings or MCP servers.

Mandor keeps its data in `~/.mandor`: settings, worktrees, unsaved notes, and a trash folder.
- Commands under `RUN` run outside the sandbox, like in your own terminal. A leader can only pick from the exact commands you approved, and only runs them in the project folder.

## Development

```sh
cargo fmt
cargo clippy --all-targets
cargo test
```

Every push is tested on Ubuntu. Run the tests on a Mac yourself before a release. To release, set the version in `Cargo.toml` and `CHANGELOG.md`, then push a tag such as `v0.1.3`.

See [REQUIREMENTS.md](REQUIREMENTS.md) for the design and its reasons, [ROADMAP.md](ROADMAP.md) for what is next, and [CHANGELOG.md](CHANGELOG.md) for what changed.

Mandor is an independent project and is not affiliated with Anthropic.

## License

[MIT](LICENSE)
