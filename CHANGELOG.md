# Changelog

## 0.3.7 - 2027-01-01

### Added
- `[LANGUAGE INDONESIA]` now changes the whole screen: buttons, questions, and errors. Keys stay the same.
- Leaders name the buttons as you see them, once you open them again.

## 0.3.6 - 2027-01-01

### Added
- `[NEW PR]` in the PR list: make a PR yourself, from any branch to another.
- Leaders can propose such a PR too, for example dev to main. You approve it in the Inbox.
- `[ACCOUNT]` in `[DETAILS]` moves a leader and its workers to another Claude account.
- `[ACCOUNTS]` next to PROJECTS chooses the accounts for workers, also for a leader you already have.

## 0.3.5 - 2026-12-31

### Added
- `[RENAME]` in `[DETAILS]` gives a leader another name, also while it works.

### Fixed
- `mandor remote` leaves your terminal as it was, without empty lines.

## 0.3.4 - 2026-12-31

### Added
- `[DEL]` under `RUN` removes a command you no longer need.
- Commands made for one worker disappear when you delete that worker.
- `[DEL]` on a stopped worker in the left column.

### Changed
- `RUN` is grouped by project, and long names are no longer cut off.
- `RUN` shows `[RUN]` for tasks that end by themselves, `[START]` for servers.
- Workers that were closed stay in the left column until you delete them.

## 0.3.3 - 2026-12-31

### Added
- Plans of a leader arrive in Telegram, with START and REVISE.
- `[COMMANDS ON]`: approve a new command from your phone, if you allow it for that project.
- `[PAUSE]` in `[PHONE]`: no messages until you leave Mandor.
- `[LANGUAGE]` in `[INFO]`: Claude and Telegram use English or Indonesian.

### Changed
- Telegram waits longer while you look at Mandor, and hurries when your laptop is closed.
- Telegram shows the whole command, and what to turn on if you cannot decide there.
- Leaders write tasks for workers in your language.
- The Inbox says why `[A APPROVE ALL]` is missing.

### Fixed
- Long tasks were cut off in Telegram without saying so.
- Empty lines after quitting `mandor remote`.

## 0.3.2 - 2026-12-31

### Changed
- Leaders tell you when a finished worker can be deleted.

### Fixed
- IN PROGRESS no longer lists issues of a stopped worker, unless they are still WIP on the board.

## 0.3.1 - 2026-12-31

### Added
- `[COPY LINK]` and `[COPY COMMAND]` when you connect a Telegram group.

### Fixed
- The code to scan for Telegram had gaps in some terminals, so phones could not read it.
- The command to connect a Telegram group was cut off.

## 0.3.0 - 2026-12-31

### Added
- Leaders can propose changes to issues and PRs: text, labels, people, comments, close, and reopen.
- The Inbox shows exactly which lines of an issue or PR change, in red and green.
- Leaders can propose PR reviews, reviewers, drafts, running failed CI again, and new releases.
- Leaders can look at the pictures in an issue or PR, such as screenshots of a bug.

### Changed
- `[A APPROVE ALL]` also takes issues and changes to issues and PRs. Releases stay one by one.

## 0.2.9 - 2026-12-31

### Added
- `[PHONE]` sends news to Telegram while you are away. Each project can have its own group.
- With `[BUTTONS ON]` you can approve commits and new workers, or reject anything, from your phone.
- Questions of Claude can be answered in Telegram too, also those with several parts.
- Your phone hears it 10 minutes before the vault locks, if something still waits for you.

## 0.2.8 - 2026-12-31

### Added
- `[APPROVE ALL]` in the Inbox list approves commits and new commands together, after showing all.

## 0.2.7 - 2026-12-31

### Changed
- Deleting a leader with `[DEL]` also deletes its Claude conversations, in all accounts.

## 0.2.6 - 2026-12-31

### Added
- Leaders see which servers your computer shares, and which address to use for them.
- Stop sharing a single server with `mandor remote share off <site>`.

### Changed
- Leaders may propose installing on a server if you ask for it. You approve every start.
- `mandor remote share` adds a server and keeps the ones that were shared before.

## 0.2.5 - 2026-12-31

### Added
- Issues show who they are assigned to, next to the status. `[FIND]` finds issues by that name too.

## 0.2.4 - 2026-12-31

### Changed
- Closing a leader also stops the commands it runs, such as a dev server. It says which ones first.
- RUN in `[DETAILS]` lists running commands first, and long lists end with `[MORE]`.

## 0.2.3 - 2026-12-31

### Added
- A clicked image or PDF shows `OPENING` until it is open, and cannot be clicked twice meanwhile.
- If it cannot be opened on your computer, Mandor there says why. Update Mandor on both computers.

## 0.2.2 - 2026-12-31

### Fixed
- The vault on WSL locks fully, also if a system service started while it was open.
- Opening it again right after that no longer fails with "still in use".
- To get this fix, run once: `sudo ~/.local/bin/mandor vault install "$USER"`.

## 0.2.1 - 2026-12-31

### Added
- `RUN` in `[DETAILS]`: start and stop a project's commands, such as its dev server, with one click.
- Leaders can start, stop, and read the output of these commands once you approve them in the Inbox.
- Commands that change data, such as migrations, can ask for your approval every time.

## 0.2.0 - 2026-12-31

### Fixed
- The vault is locked again after quitting, also if Mandor was updated while it was open.

## 0.1.9 - 2026-12-31

### Added
- `[SHARE]` in `[REMOTE]`: the other computer can open sites that only this one reaches, as by VPN.
- The same from a terminal: `mandor remote share 192.168.1.5:8000`, and `mandor remote share off`.
- Only programs in the vault there can use those sites, not other people on that computer.

## 0.1.8 - 2026-12-31

### Changed
- `[FILE]` also lists images and PDFs in the project's `backup` folder when git ignores it.

## 0.1.7 - 2026-12-31

### Added
- `mandor remote`: click an image or PDF there, and it opens on your Mac (up to 20 MB).
- `[FILE]` also lists images in the project's `screenshots` folder when git ignores it.

## 0.1.6 - 2026-12-31

### Added
- `[TERMINAL]` on the start screen opens a shell, also when there is no account or project yet.
- Select text with the mouse in a terminal to copy it. A long wrapped link stays whole.
- `mandor remote`: text copied there goes to your clipboard, and its notifications to your Mac.

### Changed
- `mandor remote` keeps trying while the other computer is off or still starting.

### Fixed
- The vault asks for the password again after Ubuntu was switched off while it was open.
- `mandor remote` no longer leaves a frozen screen when the other side is switched off.

## 0.1.5 - 2026-12-31

### Added
- `mandor remote` shows Mandor from another computer, in its own window next to the local one.
- If the connection is lost, it connects again by itself. Work there goes on.
- On a Mac: `[REMOTE]` opens that window, or stops everything there and locks the vault.

### Changed
- The vault also locks after 1 hour without you, when a window with Mandor is still open.

## 0.1.4 - 2026-12-31

### Added
- On Linux: an encrypted vault for logins and projects, for a computer you share with others.
- Create it with `mandor vault create`. Typing mandor then asks for the vault password.
- `mandor lock` stops everything and locks the vault, also from another computer over SSH.
- The vault also locks when you quit, or after 1 hour in which nothing works and nobody looks.

## 0.1.3 - 2026-12-31

### Added
- Mandor works on Ubuntu, also inside Windows (WSL 2). Notifications are still only on a Mac.
- On Linux, one command installs or updates Mandor. See the README.
- `mandor --version` shows which version you have.

### Changed
- Leaders and workers can no longer read the files with your GitHub, Claude, and SSH logins.

### Fixed
- A project check can no longer type into Mandor's own screen.

## 0.1.2 - 2026-12-31

### Added
- Mandor keeps working when its terminal closes or SSH drops. Type mandor to come back.
- [D DETACH] in the quit question: leave the terminal while all leaders and workers go on.

### Changed
- Opening Mandor in a second terminal moves it there. It no longer says it is already open.
- Only [Y QUIT] stops everything. Closing the terminal window does not anymore.

## 0.1.1 - 2026-12-30

### Added
- Workers get node_modules from the main folder right away, using almost no extra disk space.
- Find files with [F4 FIND] or [FIND] in the right column. Just type part of the name.
- FIND also searches inside files. Click a result to open that line.
- Click an image or PDF to open it in its own app, such as Preview.
- Every search waits until you stop typing for a moment, so it is lighter.
- Create a note with [+] and then [NEW FILE], and save it with [SAVE] or Ctrl+S.
- Files can be edited right away: open one, click its text, and type.
- Unsaved text is marked ● and is still there after Mandor closes.
- If Claude also changed the file you are editing, you choose which version to use.
- Pull, push, fetch, commit, and discard from the [GIT] tab on the right.
- Right-click a commit in GIT TREE to merge, switch, revert, reset, branch, or tag.
- Approve several commits, the push, and the PR in one go in the Inbox.
- The leader can also commit one by one, and asks before each next commit.
- Leaders can read more from GitHub, such as labels, CI runs, and project boards.
- The issue list shows each issue's board status, such as Todo or WIP, if there is one.
- The issue list starts with the 20 newest. Click [MORE] for the next 20.
- Pick [STATUS] to only see issues such as Todo. Your choice is kept per project.
- Leaders can get the latest code from GitHub before planning, without changing your files.
- Leaders ask with a choice box: answer one by one, then send all answers together.
- The choice box also appears next to a plan, but only when you really have to choose.
- Leaders use as few workers as possible: easy or related issues share one worker.
- Leaders read the project memory of every checked account, not only their own.
- Issues a worker is busy with are marked ● and cannot be picked. Click one to open its worker.
- Those issues stay at the top under IN PROGRESS, whatever status you filter on.
- Issues you sent with [PLAN] are marked as planned.
- Close any session with [CLOSE] in the left column. Mandor asks first if it is still open.
- [SHOW PLAN] appears at the top when Claude has a plan. Click it to open the plan again.
- Folders you pick are trusted automatically, so Claude no longer asks about them each time.
- Workers run in auto mode like leaders, so they stop less often to ask about safe commands.
- Leaders move issues to WIP on the project board once a worker starts on them.
- Leaders can propose a new GitHub issue. It is only created after you approve it in the Inbox.
- Those issues are also assigned to you. If someone else has one, the leader asks you first.
- If the board has no such status, the leader asks you which one to use.
- One worker can do several issues in turns, with a separate branch and PR for each.
- A worker can also go back to an earlier branch, for example to fix review comments.
- Workers are shown below their leader on the left.
- Workers show your own statusline too, for example how full their conversation is.
- A second Mandor no longer opens by accident, so your list of workers stays safe.
- [AWAKE] keeps your Mac from sleeping while Claude works, on battery only from 20% up.
- The bottom row shows how many sessions work or need an answer, and the latest news. Click to open.
- The bottom row also shows how many sessions wait for you, and keeps the latest news.
- The [GITHUB] tab stays when you open a worker, next to [DETAILS].
- [DETAILS] shows issues, branch, PR, last report, limits, and what waits for you.
- [DETAILS] of a leader lists its workers. Click one to open it.
- If a project folder has no git, Mandor offers to create it so workers can use the folder.
- A README that explains how to install and use Mandor, and an MIT license.

### Changed
- The first tab in the center is now called [MANDOR] instead of [CLAUDE].
- Sessions that work show a moving sign and WORKING in green, with how long.
- NEEDS ANSWER stands out on the left when Claude waits for you.
- INBOX is always visible on the left, also when it is empty.
- In a worker that tab is called [WORKER], so you can see who you are talking to.
- All documents and code notes are now in English.
- Worker sizes in F7 no longer count node_modules.
- Deleting a worker now makes sure its folder is really gone.
- Deleting a worker also deletes its Claude conversations and stops its background programs.

### Fixed
- Workers no longer vanish from the left column after reopening Mandor. Click [OPEN] to go on.
- Lines of a commit message in the Inbox are no longer red like removed code.
- Background programs are no longer left behind after Mandor closes.
- If Mandor dies suddenly, leftover programs are stopped when it is opened again.

## 0.1.0 - 2026-12-29

### Added
- Open several Claude accounts at once on one screen.
- Switch sessions by clicking the list on the left.
- Scroll with the mouse to see the history.
- A confirmation before quitting, then all sessions are stopped.
- Buttons on the bottom row for every function, by click or with F1-F8.
- The left and right columns can be shown and hidden.
- Find sessions and old leaders with the FIND button.
- When scrolling in Claude, the input box and statusline stay in place.
- A new leader popup to choose accounts, projects, worker accounts, and max workers.
- Add projects with a clickable folder picker.
- Your last choices are remembered.
- Leaders are named after their projects, and you can change the name.
- One project can use several worker accounts.
- Resume a leader's last conversation when Mandor is opened again.
- Delete old leaders from the list, with a confirmation.
- The start screen shows the new leader form, with old leaders in the left column.
- When Claude stops, you can choose to reopen or close the session.
- The default for max workers is now 5.
- Leaders can propose workers. You approve or reject them in the Inbox (F6).
- Each worker works in its own copy of the project, and cannot commit or push.
- Approve commits, pushes, and PRs one by one in the Inbox, with their changes.
- Leaders follow the project rules from CLAUDE.md and project memory.
- Workers that need your answer are marked in the left column.
- Choose a worker's base branch in the Inbox. The last choice is remembered per project.
- The Worker button (F7) reopens or deletes old workers, with a warning.
- Laptop notifications when something waits for your decision. Turn them off with F8.
- Click a notification to open the Inbox, the worker that asks, or the leader.
- The ✕ button in the left column is now [DEL] and [CLOSE], which is clearer.
- All text in the app is now in English.
- All buttons are short and in capitals, without a background colour.
- The reject button in the Inbox is now R, and more branches is now M.
- Commits, PRs, and project content follow your request and each project's language.
- GitHub issues in the right column (F3). Pick some, click [PLAN], and the leader makes a plan.
- The issue list refreshes every 5 minutes while visible, or with [REFRESH].
- Leaders can read issues, PRs, and CI results, without changing them.
- A list of PRs in the right column, with CI, conflict, and review status.
- [REVIEW] and [FIX] ask the leader to check a PR or plan its fixes.
- A [MERGE] button with a confirmation. Refused if CI failed or there is a conflict.
- Workers can continue existing PRs, including a teammate's, after you approve.
- The "needs your answer" mark now stays while Claude waits for your permission.
- Workers that were just reopened are no longer wrongly marked as needing an answer.
- Workers ask for permission less often when running checks.
- Opening an old leader no longer asks about the worktree folder.
- Leaders always open in "auto" mode, so they ask for permission less often.
- Messages from the leader are no longer lost when a worker has just opened.
- Leader messages can no longer answer a permission dialog a worker is showing.
- Mandor can run project checks, such as lint and tests, before a commit enters the Inbox.
- Commits that fail the check stay out of the Inbox, and the leader is told why.
- Old leaders can now read Mandor's latest guide.
- The 5-hour and 7-day limits of each account are at the bottom left. Click for details.
- Choose the worker account in the Inbox, with a warning if its limit is almost used up.
- When a limit is reached, Mandor offers another account for the worker or leader. You approve.
- A [SWITCH] button in the limit details to change accounts at any time.
- A leader that switched accounts can still read project memory from its old account.
- The [GIT] tab in the right column shows files a worker changed, while it works.
- The [FILE] tab shows all project files. Click one to read it below Claude's screen.
- [DIFF] and [FULL] switch between the changes and the file content.
- Waiting proposals are shown in the left column. Click one to open it.
- Claude's questions now appear in the Inbox too, and disappear once you answer.
- [OPEN] in the Inbox shows everything that waits, one line per item, and can be scrolled.
- More space between the Inbox and the limits in the left column.
- The right column starts open, in the order [FILE] [GIT] [GITHUB].
- Folder names and code that were dark blue are now cyan, which is easier to read.
- Center tabs now belong to the selected session: Claude, files, and diffs.
- The center can be split into two rows, so you can chat while viewing a file.
- [+] in the center opens a plain terminal in the open project's or worker's folder.
- [GIT TREE] shows commit history with branch lines. Click a commit to see its content.
- The right column shows [FILE] first when Mandor opens.
