# Mandor: Requirements

A terminal app (TUI) for managing many Claude Code agents across many projects from one screen. The user only talks to one **leader**. The leader splits work between **workers**, checks their results, and reports back.

## Decisions

| Topic | Decision |
|---|---|
| Form | TUI, a single Rust app, usable on a laptop and on a server over SSH |
| Display | Ratatui + crossterm; clicking, scrolling, and dragging with the mouse are supported |
| Terminal inside the app | Built in: `portable-pty` + `alacritty_terminal`, without tmux and without a daemon |
| Session lifetime | Sessions go on without a terminal. All of them stop with `[Y QUIT]` (this is intended) |
| Leader | There can be more than one, each working on the projects the user picked |
| Accounts | The user decides the leader account and the worker accounts per project |
| Editor | A simple text editor in tabs, following Zed's habits |
| Permission | Splitting work, commit, push, and PRs wait for the user's approval |

The core of the app (sessions, worktrees, GitHub, permissions) is separate from the display, so that another display can be added later.

## Layout

```
┌ PROJECT & AGENT ──┬ [MANDOR] [TERM 1 x] [+] ─────────┬ File  Git [GitHub] ┐
│ ★ Leader     idle │                                  │ PR 3  Issue 12 CI ✓│
│                   │  Claude Code (terminal)          │                    │
│ ▾ store           │                                  │ PR                 │
│   ● w1 #1201      │                                  │ #1203 ready        │
│     running 3m    │                                  │ #1204 CI failed    │
│   ◐ w2 #1202      ├ [login.ts x] [DIFF a.ts x] ──────┤                    │
│     needs answer  │  Terminal / file / diff          │ Open issues        │
│ ▸ cashier-ai      │                                  │ #1201 CSV import   │
├───────────────────┤                                  │ #1202 ...          │
│ INBOX (1)         │                                  │                    │
└───────────────────┴──────────────────────────────────┴────────────────────┘
 [F1 LEADER] [F2 LEFT] [F3 RIGHT] [F4 FIND] [F5 NEW] [F6 INBOX] [F7 WORKER] [F8 NOTIF] [AWAKE] [REMOTE] [^Q QUIT]
```

- **Left:** projects, agents, status, and last activity. A session that works has a moving sign and `WORKING 3m`, one that waits for the user `NEEDS ANSWER`; both are bold and coloured, the rest is dim. This is read from the sign Claude Code puts in front of its title. The title itself is in `[DETAILS]`. Below that the Inbox, which is always visible so that new users know it exists (left out when empty on short screens), then the account limits. The Inbox holds Claude's questions (`question`), sessions that stopped with an error (`notice`), and proposals. Click a question to open its session: it is still answered on Claude's screen, and its line disappears once the dialog closes. Click a proposal to open its approval. The left column fits at most 5 lines. `[OPEN]` opens a dialog with all of them, one line per item: type, name, short content, and how long it has been waiting. `F6` opens the next waiting item right away. Proposals from the same worker are still decided in order, because they build on each other.
- **Center:** the tabs of the selected session, not a list of sessions. The first one is always there: `[MANDOR]` for a leader, `[WORKER]` for a worker; other tabs hold a file, diff, terminal, or git tree, and can be closed with `x`. It can be split into two rows (`[SPLIT]`, `[UNSPLIT]`), each with its own tabs, and the divider can be dragged. Newly opened tabs go to the bottom row so that Claude stays visible. `[UP]` and `[DOWN]` move a tab. Each session remembers its tabs while Mandor is open.
- `[+]` shows the choices `[NEW FILE]`, `[TERMINAL]`, and `[GIT TREE]`. The git tree holds the latest 500 commits of all branches with their branch lines. Click a commit to see its message and changes.
- `[TERMINAL]` opens a plain terminal in the session's folder: the worktree for a worker, the project folder for a leader. This terminal belongs to the user with full rights, does not go through the Inbox, and cannot be used by leaders or workers. Closing it is only confirmed if a program is running. If its session closes, the terminal keeps running and comes back when that session is reopened. All terminals stop when Mandor closes.
- **Right:** the tabs `[FILE]` (file tree), `[GIT]` (changes), `[GITHUB]`, and `[DETAILS]` (the open session). It starts open on screens of 120 columns or more. `[FILE]` is shown first.
- Clicking a worker opens its terminal in the center, and the right column follows to that worker's project and branch.
- The left and right columns can be hidden on narrow screens.
- **Every feature must have a clickable button.** Keys are only shortcuts.
- Mandor only uses F1-F8 and ^Q. Other keys are passed on to Claude Code.
- **Summary in the bottom row,** in the free space before `[^Q QUIT]`: how many sessions work (green) and need an answer (magenta), `awake` while the Mac is really kept from sleeping, and the latest news, such as `w1 finished 2m ago` or `push failed for w1 1m ago` (red). Clicking one opens its session. If none works or asks, it says how many are `waiting` for the user. The news is saved, so it is still there after reopening Mandor. An answer in the session being viewed is not news. What is zero is left out, and on narrow screens the news is cut first, never the buttons.
- Only one Mandor runs at a time, because two would write the same list of leaders and workers. Other projects get their own leader in the same Mandor (`[F5 NEW]`). The lock is `~/.mandor/mandor.lock`.
- **Without a terminal:** `mandor` starts a background process that owns the screen, or comes back to the one that runs. It is shown in one terminal at a time: opening it elsewhere moves it there. A closed window or lost SSH connection stops nothing. `[^Q QUIT]` asks: `[D DETACH]` leaves the terminal, `[Y QUIT]` stops everything.
- **How:** the client (`src/background/client.rs`) passes raw keys and output over `run/screen.sock` to the host (`src/background/host.rs`), which owns the PTY of the screen. If the host dies, the screen stops all sessions. A slow connection skips output and gets a fresh screen, so it never holds up the sessions. Sessions may not reach this socket, because it can press keys in the Inbox.
- Claude sessions use fullscreen mode: only the messages scroll; the input and statusline stay in place.

## Start screen and new leader popup

The start screen shows the new leader form in the center, and old leaders in the left column. Click an old leader to resume it. Mandor never resumes a session automatically.

- Once a session is open, old leaders stay in the left column, below the sessions. If there are many, the list can be scrolled.
- `[RENAME]` in `[DETAILS]` changes the name the user sees (at most 40 letters, not used by another leader; empty brings back the first one). Only a title is saved: the folder, the workers, and Claude's conversation keep the first name. Workers cannot be renamed, because their branch and folder have that name.
- The `[DEL]` button below the name deletes a leader after a confirmation. A folder with content is moved to `~/.mandor/trash`. Its Claude conversations are deleted in all accounts, as for a worker, and the confirmation says so. Project folders and project memory are not touched. `[CLOSE]` keeps everything.
- A session that exits normally (`/exit`) is closed right away, and its leader returns to the list of old leaders.
- **Everything is in English**: all text in the code of the app (the screen can show it in the language of `[LANGUAGE]`), the instructions for leaders and workers, documents, code comments, and commit messages. Leaders answer in the language of the user's request. Commits, PRs, and content of the user's projects use the language of that project, because each project can differ.
- **Buttons** are written in capitals in square brackets, as short as possible, without a background colour: `[DEL]`. The shortcut comes first: `[Y APPROVE]`.
- A session that stopped because of a problem stays visible so that its message can be read, with the buttons `[ENTER REOPEN]` and `[ESC CLOSE]`.
- Every session in the left column has `[CLOSE]`. A session that is still open is confirmed first, with a warning if Claude is working. Claude and the programs it started are stopped, the conversation is kept. Commands of a closed leader (`mandor run`) stop too, and the question names them. Its workers and the terminals of the user keep running.
- Workers without a session stay below their leader as `stopped`, whoever closed them, with `[OPEN]` and `[DEL]` (asked first, as in F7). The newest 3 are shown (1 on a short screen), the rest is behind `[MORE]`, which opens the worker list. Nothing starts until the user clicks it, or the leader sends that worker a message.
- `[F4 FIND]` searches open sessions, old leaders, and files in the folder of the open session. `[FIND]` in the `[FILE]` tab only searches files. Every search, including branches, issues and PRs, and project folders in the leader form, waits 0.3 seconds after the last keystroke. Enter does not wait. Several words can be separated by spaces, and matches in the name come first. From 3 letters on, file contents are searched too, exactly as typed (upper and lower case are the same), at most 100 lines, without files ignored by git and binary files. On narrow screens the left column starts hidden, so old leaders are opened with that button.

```
┌ New leader ───────────────────────────────────┐
│ Leader account  ( ) me  (•) job  ( ) sc       │
│                                               │
│ Projects                Worker accounts       │
│                         me   job  sc          │
│ [x] store.2.1           [ ]  [x]  [x]   [DEL] │
│ [x] cashier-ai          [ ]  [ ]  [x]   [DEL] │
│ [ADD]                                         │
│                                               │
│ Max workers at once  [-] 5 [+]                │
│                                               │
│ [CANCEL]  [NEW]                               │
└───────────────────────────────────────────────┘
```

- The `[ADD]` button opens a folder picker. Projects only hold folders the user added.
- There can be more than one leader. Each has its own folder in `~/.mandor/leaders/<name>`. The name comes from the projects, for example `store.2.1-cashier-ai`, and can be changed when creating it.
- Settings and the list of leaders are stored in `~/.mandor/config.json`. Projects are given to the leader through `--add-dir`.
- The last choices are remembered, including the worker accounts per project.
- The limit of each account is shown next to its name.
- Projects can be added or removed without starting the leader over.
- One project may use several worker accounts. Mandor spreads workers to the account with the fewest, unless the user decides. Accounts that are not checked are never used.
- A worker uses the same account until it finishes. Max workers is the total, not per account.
- Changing a worker account applies to the next worker. Changing the leader account means starting a new leader.

## Workflow

1. The user writes a task to the leader, for example "work on #1201 and #1202".
2. The leader proposes how to split the work. The user approves.
3. The app creates workers with a worktree and an account that fits the project. A leader may only create workers in the projects that were picked.
4. Workers are free to edit files and run tests in their worktree.
5. The leader checks the results, then reports.
6. The leader writes the commit messages and decides how to split the work. Commit, push, and PRs enter the Inbox, one by one or all in one proposal. The user looks at the diff, then approves or rejects.

A leader is a normal Claude Code session that uses the `mandor` command, for example to create workers, send messages, and check status.

## Rules

- Permissions are enforced by the app, not just by the prompt. A worker must not be able to get around them from its terminal.
- On exit, whole process groups are stopped, including dev servers and other processes Claude started.
- `[^Q QUIT]` is confirmed while a session is open, with `[D DETACH]` as the other choice.
- Leaders are resumed with `--resume` to the last conversation in their folder, so it stays right after `/clear`.

## GitHub features

For the selected project: the number and list of PRs, open issues, closed issues, and CI status. Data is fetched with `gh`.

## Viewing and editing files

- Click a file in the file tree to open its full content with syntax highlighting.
- `[DIFF]` and `[FULL]` switch between the file content and the diff.
- Files are shown in the center column, below the terminal. Typing still goes to Claude until the file panel is clicked. After that the file can be typed in directly, and in a diff the buttons show their shortcuts (`[D FULL]`, `[ESC CLOSE]`). Click the terminal to go back.
- The `[GIT]` tab compares a worker's worktree with its base branch, including uncommitted changes. For a leader: the uncommitted changes in the project folder.
- Refreshed every 3 seconds while visible, less often for large repos. Files ignored by git are not listed, except images and PDFs in `screenshots/` and `backup/`, where agents can save them without a commit. Symlinks out of the folder, binary files, and files over 1 MB are not shown. Images and PDFs open in their Mac app with `open`, from `[FILE]`, `[GIT]`, and FIND. Nothing else does, because `open` can start programs and workers can create files. SVGs open in Preview, because a browser would run their scripts; their changes in `[GIT]` are shown as text.

### Editor rules

- `[NEW FILE]` can be written in right away without asking for a name. The name and folder are only asked when saving, starting from the session's folder. `~/...` or a full path also works. A name that is already taken is refused.
- `[SAVE]` or `^S` saves. `●` in a tab means unsaved, and goes away when undoing back to the original.
- Unsaved text is stored every second in `~/.mandor/drafts`, one file per leader or worker, readable only by the user. It survives closing the session, quitting, and crashes. It is deleted together with its leader or worker, and the confirmation says how many there are.
- Closing an unsaved tab is confirmed first: `[SAVE]`, `[DISCARD]`, or `[CANCEL]`.
- Files that Claude changes too: if the user has not edited it, the content is refreshed by itself. If they have, their text is kept and saving asks: `[OVERWRITE]` or `[RELOAD]`.
- Keys: `^Z` undo, `^Y` redo, `^C` `^X` `^V`, `^A` select all, `^N` new file, `^W` close tab, `Tab` and `Shift+Tab` indent, `Option+↑↓` move lines. Double click selects a word, triple click a line.
- Files that are not UTF-8 can only be viewed. Symlinks out of the folder are never written.

## The user's own git commands

- Only for a leader's project folders, and only from the user's clicks. Leaders and workers cannot use them. Worker changes still go through the Inbox, so the menu in a worker's git tree can only view and copy.
- **`[GIT]` tab:** `[PULL]`, `[PUSH]`, `[FETCH]`, then `[COMMIT]` and `[DISCARD]` for the checked files. Others are left out, even if already staged. Right-click a file to open or discard it.
- **Git tree:** right-click a commit, or use `[MENU]`: view the diff, copy the SHA, create a branch or tag, merge, switch, push, revert, soft reset, and hard reset.
- **Confirmation** for merge, push, revert, reset, discard, and abort. It shows how many commits or files are affected.
- **Pull** only fast-forwards. If both sides have new commits, the merge is confirmed first. **Push** never forces.
- **Hard reset** puts changes in `git stash` first, and is cancelled if the stash fails. **Discard** restores files to the last commit, and moves new files to `~/.mandor/trash`.
- **Conflicts:** the files are listed. Fix them and then `[COMMIT]`, or `[ABORT]`. A commit is refused while conflict marks remain.
- One command at a time per project. It can be stopped with `[STOP]`, and stops when Mandor closes. Project hooks still run, as in a terminal.

## Findings

- **Account limits:** from the `rate_limits` Claude Code sends to the statusline. Mandor sits in between through `--settings`. New numbers only exist after the first response, so an account that has not run yet uses its last numbers. Information only, not a restriction. Stored in `~/.mandor/limits.json`. The user's own statusline is still shown, in leaders and workers. It is the only personal setting a worker gets.
- **Worker accounts** are only changed by the user, because not every account has that project. The Inbox shows the accounts checked for the project with their limits, and warns from 90%. The initial choice does not depend on limits.
- **`[ACCOUNTS]`** next to PROJECTS in `[DETAILS]` checks or unchecks worker accounts per project while the leader stays open. Every project keeps at least one. Workers keep the account they use; a worker still waiting in the Inbox goes to a checked one. Memory of a new account is read once the leader is opened again.
- **Switching accounts** for a worker or leader that reached its limit always needs approval in the Inbox. Its conversation is copied, and the old one stays. A worker can only move to accounts checked for its project. A leader can move to any account, with a warning if the account is not checked. The leader can still read the project memory of its old account, but it is not copied and not changed. Claude Code also asks for its own confirmation, which the user answers.
- **`[ACCOUNT]`** in `[DETAILS]`, or `[SWITCH]` in the limits popup, moves the open session at any time. The popup shows the limits of each account and is the approval, so nothing goes to the Inbox. A leader can take its workers along; those not checked for the account stay, with the reason. Open sessions are opened again, and told to continue if they were halfway. Stopped ones only change account and stay closed.
- **Blocking commits:** the Claude Code sandbox with `denyWrite` on the main `.git` and `allowUnsandboxedCommands: false`. Git hooks and a `git push` permission rule alone can be bypassed.
- **Blocking push and PRs:** network access to GitHub is closed for workers, because the `gh` token is in the Keychain. Mandor runs commit, push, and PRs after approval.
- **Tested through Claude Code (29 December 2026):** commit, push, `gh`, and writing to the main repo are refused. A worker also cannot change `.git` in its worktree or `.claude/settings*.json`.
- **Leaders** use the same sandbox: they only read projects and worktrees. Leaders are always opened in "auto" permission mode, and worktrees get read permission only (not `--add-dir`, because that asks a question on every open). They reach Mandor through a socket that workers cannot reach.
- **Linux:** the sandbox cannot open one single socket, only all of them. So leaders use a mailbox in their own folder (`src/ipc/mailbox.rs`): a file with the command, and named pipes that wait by themselves. Never use `allowAllUnixSockets`, because `run/screen.sock` can press keys in the Inbox.
- **Logins** (`src/secrets.rs`) cannot be read by leaders and workers, neither in the shell nor with Claude's Read tool. On Linux they are plain files, not in a Keychain.
- **Tested on Ubuntu 24.04 in WSL 2 (31 December 2026)** with Claude Code 2.1.358 and a fake API server: logins, sockets, Windows programs, GitHub, and writing elsewhere are refused.
- **Vault (Linux, `src/vault.rs`):** a LUKS file in `/var/lib/mandor-vault`, mounted on `/vault/<user>`. `HOME` and `TMPDIR` point into it for everything Mandor starts, so that nothing has to be moved one by one. `gocryptfs` needs no root, but `git status` took 0.6 instead of 0.03 seconds.
- **Root in the vault:** only `src/vault/helper.sh`, through one sudo rule for `create`, `open`, and `close`. It takes no paths, and all its places belong to root. The password goes straight to `cryptsetup`. The sandbox blocks `sudo` for leaders and workers.
- **Locking** happens in a process of its own, outside the vault. It stops Mandor, then other programs that still use the vault, and says so if it fails. A program in a Mandor terminal counts as work, an idle shell or a waiting question does not. A window that only shows Mandor does not count either, because it may stay open all night.
- **Releases:** a `v*` tag runs all tests on Ubuntu and publishes the Linux program with its SHA-256. macOS is tested and built locally, because GitHub often has no free Mac. `install.sh` checks it. Mandor never updates itself, because it must be quit first.
- **Worktrees** are in `~/.mandor/worktrees/<project>/<worker>` with the branch `mandor/<worker>`. `.env*` files are copied along, and the worktree is kept until the user deletes it.
- **Deleting a worker** cleans up everything: its background programs, its worktree folder, and its Claude conversations in all accounts (`projects`, `file-history`, `session-env`). A branch with unsent commits is kept. The folder entry in `.claude.json` is not changed, because that file also holds login data and is in use by Claude.
- **Background programs** are listed every second by their parent, group, and terminal session number, then stopped on quit. The record is in `~/.mandor/run/<pid>.json`: if Mandor dies suddenly, what is left is stopped when Mandor is opened again, after comparing process start times. Apps opened with `open` and Docker containers are not descendants of Mandor, so they are not stopped.
- **`node_modules`** is copied from the main folder in a space-saving way, including in subfolders: the content shares disk space until something changes. It is not copied if git does not ignore it, and never copied in full if the disk does not support this. Caches inside it are left out. Mandor does not run an install. Workers and leaders are told if packages are missing or the lockfile differs.
- **Worker screen (F7):** all workers with their uncommitted changes, unsent commits, and folder size. Click to reopen, `[DEL]` to delete the worktree after a confirmation. The branch is only deleted if all its commits exist elsewhere. A leader that still has workers cannot be deleted.
- **GitHub issues and PRs (F3):** while a leader is open, the right column holds the open issues and PRs of its project. An issue on a GitHub project board also shows its status there, such as Todo or WIP. The 20 newest are shown first, and `[MORE]` adds 20. `[STATUS]` shows only one status, kept per project. `[FIND]` still searches all fetched issues (at most 200), and checked issues always stay visible. Check issues and click `[PLAN]`: the leader reads the issue and related code, then writes a plan and waits for approval. `[PLAN]` sends nothing if the leader's input box has text or a dialog is open.
- **Issues in progress:** a leader must name the issues of a new worker. While the worker is proposed or open, and after it stopped as long as the board says WIP (or In progress, Doing, or there is no board), those issues show `●` and the worker name, for every leader with that project, and cannot be checked. Clicking one opens the proposal, the worker, or the worker list if it stopped. They are listed under `IN PROGRESS` above `[STATUS]`, because the status filter does not apply to them, and not again below it. 3 are shown at first, the rest with `[MORE]`, and the part is left out if there are none. Issues sent with `[PLAN]` show `planned` but can be planned again. Work outside Mandor is not known, and the status on GitHub is not changed.
- **PRs:** `[REVIEW]` asks the leader to check the code and report. `[FIX]` asks for a plan to fix CI, conflicts, and review comments. Neither writes anything on GitHub.
- **A worker can continue an existing PR**, including someone else's. The proposal enters the Inbox with the name of the PR's owner. Commits and pushes are still approved one by one, and pushes are never forced. If the owner adds commits, the worker has to sync first.
- **PRs that cannot be continued:** from a fork, already closed, or with a shared branch (for example `dev` to `main`). Only one worker may hold a branch. Its local branch is named `mandor/pr-<number>-<name>`, so that the branch the user has open is not touched.
- **`[MERGE]` is only for the user.** Leaders and workers cannot merge or propose it. One PR at a time, with a confirmation. Refused if there is a conflict, CI failed or is not done, it is a draft, repo rules block it, or there is a new commit since the confirmation opened. Uses a merge commit, and the branch is not deleted.
- **`[NEW PR]`** makes a PR from any branch to another one on GitHub. Title and text come from the commits and can be changed, without using an agent. It shows the number of commits and files, and conflicts as a warning. If the branch has commits that are not on GitHub, the button says `[^S PUSH + CREATE]`; the push is never forced. Refused if there is nothing new, both sides have commits the other lacks, or the same PR is already open. If it fails, the text stays. Leaders can propose such a PR with `pr new`, only between branches on GitHub and without a push. It is approved alone, never with `[APPROVE ALL]` or Telegram, and refused if the branch got other commits since.
- **When data is fetched:** when the right column opens, every 5 minutes while visible, and when `[REFRESH]` is clicked. One fetch uses about 1 of the 5,000 GitHub requests per hour. If it fails, the old list stays.
- **Leaders ask with choices:** decisions are asked through Claude Code's question box, up to 4 at once, with the leader's recommendation first. The user answers one by one and sends all answers together. This also holds when Claude Code shows the plan in its side panel. If there is nothing to choose, no box appears and `[ Start ]` next to the plan is enough.
- **`[SHOW PLAN]`** is shown next to `[SPLIT]` while Claude Code has a plan whose panel is closed. It presses the right arrow, and only if the input box is empty. It depends on the text `→ for plan` in Claude Code.
- **Picked folders are trusted:** before a leader or worker is opened, Mandor marks its projects (and `~/.mandor/leaders`) as trusted in that account's `.claude.json`. Only folders the user picked, only in the account that is used. The new leader popup says so. If the file is locked or unreadable nothing is written, and Claude Code asks as before.
- **Auto mode for leaders and workers:** both are always opened in auto mode, also when reopened. It does not loosen their limits: the sandbox, the locked folders, and the GitHub block stay, and commits, pushes, and PRs still go through the Inbox.
- **Assignee:** each issue shows who it is assigned to behind its status, the user first, then `+1` for others. It comes with the same request, and the user's login from the settings of `gh`. On little room the name is cut first. `[FIND]` searches all of the names.
- **Board status:** when a worker starts, its leader moves the issues to the status for work in progress (WIP or In progress) with `mandor issue move`, without another approval. A status that is not on the board moves nothing; the leader then asks the user which one to use. The same command assigns the issues to the user (the `gh` login), never to anyone else; if someone else already has one, nothing changes and the leader asks. Mandor never moves cards by itself.
- **New issues:** a leader proposes one with `mandor issue new`, and it goes through the Inbox because others see it. The Inbox shows the repo, labels, board status, assignee, title, and full text. Labels, board, and status are checked before that. After approval, Mandor creates it and puts it on the board. Only the user can be assigned. If only the board fails, the leader is told that the issue exists, so that it is not created twice.
- **Changes on GitHub (`src/github/change.rs`):** edit, comment, close, and reopen issues and PRs; review, draft, reviewers, and CI rerun for PRs; and releases with their tag. All of them go through the Inbox, with the changed lines of a text. Labels, people, and tags are checked first, because GitHub silently ignores some mistakes.
  - Right before the change Mandor reads it again. If the title, text, state, commit, or CI it is based on is different, nothing is changed. Labels and people of others always stay. A review belongs to the commit that was reviewed, and a release to the commit that was shown.
  - Leaders can never merge, delete issues, comments, or releases, or force a push.
- **Pictures (`src/github/images.rs`):** saved in `~/.mandor/images/<leader>`, which the leader can only read. Only from GitHub's own servers, only real picture files, at most 20 of 20 MB. Deleted with the leader.
- **One worker, several branches:** a worker has one folder but can do issues in turns, each on its own branch and PR (`mandor worker branch`). The next branch starts from the latest base, so it does not contain earlier work until that PR is merged. Switching needs no approval, but is refused while the worker is working, a proposal is waiting, or something is not committed and pushed. It can go back to an earlier branch. Deleting a worker keeps every branch with unpushed commits.
- **Left column:** open workers hang below their leader (`├─`, `└─`). A worker whose leader is closed stands alone.
- **Right column tabs:** `[FILE] [GIT] [GITHUB] [DETAILS]` for leaders and workers. In a worker, GITHUB shows its leader's projects, and `[PLAN]` goes to that leader. When narrow: `[GH]`, `[INFO]`.
- **`[DETAILS]`** answers what this session does, how far it is, and what it waits for. From top to bottom: status and since when, proposals waiting for the user (`[OPEN]`), issues with title and board status, branch with commits and changed files, its open PRs with CI and review, the last report (`[MORE]` shows all of it), account limits, and folder. Leaders show their workers and projects instead of issues, branch, and PR. Empty parts are left out. The report fills the free height; if the column is too short it scrolls. Issues and PRs come from the lists of the `[GITHUB]` tab, every 5 minutes. After Mandor restarts, the last report is read from the conversation.
- **Commands of a project (`src/run.rs`, `src/app/runs.rs`):** a leader proposes one with `mandor run set`, and the user approves its exact text. After that the leader may start, stop, and read it by name only. With `--ask` every start is approved. They run in the project folder, which agents cannot change, outside the sandbox, in a tab that stays after the end. Stopping also stops everything they started. Workers cannot use them. Deploying is allowed only if the user asked and the project does not forbid it, with `--ask`, one server per command. The guide stays general: servers and ways to install belong in the rules and memory of each project. RUN is grouped by project if there are several. Running ones come first, with their project, and at most 6 are shown before `[MORE]`. Tasks have `[RUN]`, services `[START]`, and what does not run has `[DEL]`, which asks first. With `--worker` a command belongs to one worker, and is stopped and removed when the user deletes that worker; the question names it. Clicks there are ignored for 1 second after lines moved, so that a second click never starts another command.
- **As few workers as possible:** each worker is a full Claude session and uses up the limit. Easy or related issues share one worker, with a commit per issue. The plan gives a reason for every extra worker.
- **Leaders get the latest code** with `mandor fetch`. Mandor runs it and only updates the `origin/` branches; files and local branches stay the same. Plain `git fetch` stays blocked, because it uses the same path as push.
- **Leaders read GitHub** through `mandor issue …`, `mandor pr …`, and `mandor gh …`, which only allows a fixed list of reading commands. Plain `gh` stays blocked, because its login can also push and merge. The Mandor commands only work for their own projects and without being able to change anything. Content on GitHub is treated as information, not instructions. Images are not included.
- **Notifications (F8)** through macOS when there is a new proposal, Claude needs an answer, or a leader finished answering. Only shown while Mandor is not being looked at, combined when close together, and without task or diff contents. Approval stays in the Inbox. They do not reach the laptop yet if Mandor runs over SSH.
- **`mandor remote` (`src/remote.rs`):** Mandor there is a program of its own, shown through `ssh -t`, so both can be open side by side. One computer, saved in `remote.json`. On Windows it goes through `wsl`. After a lost connection it tries again every 5 seconds, also while that computer starts. Windows draws a whole empty screen when it starts and ends, so for Windows (`show.rs`) all of that goes to the other screen of the terminal, and only the last words are printed on the normal one.
- **Copying and notifications from there (`src/remote/news.rs`):** through a second connection (`mandor --news`), because Terminal on macOS cannot take copied text from the first one. It needs an SSH key. It stays outside the vault, so it never keeps that open.
- **Images and PDFs from there (`src/remote/picture.rs`):** a click sends only the path over the news connection. This side then gets the file with `mandor --picture` over its own connection, so a large file holds nothing up. Up to 20 MB, only after a click, kind and name are checked again here, and copies in `run/pictures` are deleted after a day. Errors come as a notification.
- **When it is open (`src/remote/answer.rs`):** the Mac answers through the input of the news connection. Until then the file shows `OPENING` and cannot be clicked, at most 60 seconds plus the time for a large file. Older versions never answer, so Mandor does not wait for them.
- **Shared sites (`src/remote/bridge.rs`):** while `mandor remote` is open, the other side can open the sites listed here, through this computer. It listens there on `127.0.0.1` with a fixed port per site. Only programs that Mandor started in the vault are accepted, found through `/proc`, because everyone on a shared computer reaches that address. This side checks the site again. Off until `[SHARE]`, and another address clears the list. `mandor remote share` adds sites to the ones shared now. This side tells Mandor there what is shared (`answer.rs`), and `mandor run list` shows it to leaders with the address on `127.0.0.1`.
- **Leaders on Linux need a browser outside the sandbox:** shell commands there have their own network, so they reach neither `localhost` nor shared sites. Playwright MCP does. Chromium opens a shared site under its own address with `--host-resolver-rules=MAP <site> 127.0.0.1:<port>`.
- **Services on WSL:** `/` is a private mount there, so a service that starts while the vault is open keeps its own copy of the mount, and with it the key. The helper takes those copies away with `umount -i -N`, which runs no program from that service.
- **WSL switched off while the vault is open:** the key stays in the kernel until Windows stops WSL. So opening the vault first throws an old key away, and asks for the password.
- **SSH server of Windows:** with a terminal it always returns exit code 0, and it redraws the screen while it closes. So whether Mandor is installed is checked once without a terminal, and the cursor is put back on this side.
- **`[AWAKE]`:** while a leader or worker works, or Mandor runs a check, git command, push, or PR, the Mac does not sleep, and for 1 minute after that. Also on battery, until it drops below 20%. The display still turns off and locks. Waiting for the user does not count, and closing the lid still sleeps. It uses `caffeinate` from macOS, which stops together with Mandor, and changes no system setting. On by default, and the choice is remembered.
- **`~/.mandor/Mandor.app`** sends the notifications, created automatically from `src/notifier.applescript` with `osacompile`. It only contains that script: show the message Mandor left, or bring up the terminal when the notification is clicked. A click also opens the place the last notification refers to: the Inbox, the worker that asks, or the leader. Approving from a notification is not possible, because the diff has to be seen first.
- **Commit content is locked when proposed.** Later worker changes are not included, and copies of `.env*` never are. Rejecting a commit also cancels the later commits of that worker.
- **Phone (`src/phone/`, `src/app/phone/`):** a Telegram bot of the user, one per computer, and a group per project. The group is connected by scanning a code; whoever does that is its owner. Projects without a group are never told. Told when nobody used Mandor for 3 minutes, or 2 minutes while looking elsewhere, or after 10 seconds if no terminal shows it. `mandor remote` gives a sign every 10 seconds; after 40 seconds without one, that computer sleeps. `[PAUSE]` lasts until then. `F8` does not change it.
  - **`[BUTTONS OFF]`**, the start: only how many things wait and of which kind. **`[BUTTONS ON]`** also sends titles, tasks, and questions, never code. Only the owner can press. A button belongs to one proposal exactly as it was sent, and dies with this run of Mandor.
  - **From the phone:** approve commits and new workers, start a plan or send it back, reject anything. With **`[COMMANDS ON]`** also add a command, but not one that removes "ask every time". Never approve pushes, PRs, issues, git, accounts, or a start there.
  - **Long text** comes in up to 5 messages, the buttons under the last one. If it is longer, or a part did not arrive, it cannot be approved there.
  - **Plans:** a hook reports `plan-for-review.md` when a leader writes it, and it waits once the leader finishes. START and REVISE type what the panel of Claude Code sends (`Start the plan`, `On the plan: …`). Plan mode is answered through the hook, like questions.
  - **Questions:** a `PermissionRequest` hook waits next to Claude Code's own dialog, so both can answer. It ends on `PostToolUse`, on the next message, or when the dialog is gone (Esc). Claude Code itself does not stop it.
  - **The token** is in `~/.mandor/phone`, which leaders and workers cannot read, and goes to `curl` through stdin. In development `MANDOR_TELEGRAM` sets a fake server.
- **`[LANGUAGE]` (`src/language.rs`):** AUTO, English, or Indonesian, for the whole screen (at once), messages on the phone, and what Claude writes to the user (in sessions opened from then on). AUTO is an English screen and answers in the language of the chat. Keys stay the same in every language (`[Y APPROVE]` is `[Y SETUJU]`), and words of development stay English (commit, push, branch, PR, leader, worker). Leaders get the button names of the screen in their guide. Code, commits, PRs, messages of git and GitHub, and replies to leaders and workers are not translated. In the code, `t("...")` and `say!("...", x)` translate a text, and `language::error` an error. Translations are only in `src/language/indonesian/` and `src/language/indonesian.rs`, the one place where text is not English. A test fails if a text has no translation.
- **`[A APPROVE ALL]` (`src/app/batch.rs`):** in the Inbox list, if at least two proposals fit: commits, checks, adding or removing commands, new issues, and changes on GitHub except releases. It first shows all of them in full, and approves only what is shown there, in order. If a commit fails, later ones of that worker are cancelled. Never included: anything with a choice (new worker, account, git), pushes, new PRs, releases, a merge of the base, starting a command, and what a worker proposed after one of those.
- **Everything in one proposal:** `worker deliver` holds several commits, the push, and the PR. The Inbox shows a summary, then the changes of each commit. Either all commits are made or none. If the push or PR fails afterwards, the commits stay on the branch and the leader is told what was done. If the user wants to commit one by one, the leader proposes one and asks before the next.
- **The base branch** is asked in the Inbox when approving a worker, from the list of branches on the remote. Order of the initial choice: the leader's proposal, the last choice in that project, `dev`, then the main branch. Without a remote, a local branch is used and push/PR are not available.
- **Folders without git:** workers need git, so the Inbox first asks to create it with `[Y CREATE GIT]`. The same goes for an empty git, and for a folder that a parent project ignores. It makes one local commit and changes no files. Possible secrets, packages, and folders with their own git are left out and listed in the question. Afterwards the waiting workers are proposed as usual.
- **Push** only goes to the worker's branch, never forced, and is refused if it is behind `origin/<base>`. Merging `base` also goes through the Inbox.
- **Working rules:** leaders read the project's `CLAUDE.md` and the project memory of their own account and of every account checked for that project, because accounts are picked by their limits. The memory of other accounts is never copied or changed. If notes contradict each other, the newest one counts. Built-in rules: one commit per feature, no co-author. Project rules take priority.
- **Git hooks** are not run for workers, because a worker can change them.
- **Check before a commit:** one command per project, proposed by the leader from the project rules and approved once in the Inbox. Mandor runs it in the worker's folder before the commit enters the Inbox. If it fails, the commit does not enter and the leader gets the output. At most 10 minutes.
- **Limits of the check:** through macOS `sandbox-exec` (`src/check/mac.sb`) or `bwrap` on Linux (`src/check/linux.rs`), because a worker can change its scripts. It can only write in the worktree and its temporary folder, without internet. What is checked is the folder content. If a commit only holds part of it, the Inbox says so. The leader can skip it with `--no-check`, and the Inbox shows a warning.
- **Messages from leader to worker** are held while the worker is starting, shows a dialog, or has the user's text in its input box.
- **Personal settings and MCP** are not loaded in workers, because they can open up the sandbox.
- **Its limits:** the sandbox only covers shell commands. MCP and hooks run outside it.
- **Leftover processes:** Mandor scans session descendants every second and recognises a marker in their environment. A gap on macOS: Apple's own programs that leave their parent in less than a second.

## Undecided

- [ ] A safe number of workers for a laptop with 8 GB of RAM. An idle Claude session uses about 100-170 MB, Mandor about 5 MB.
