# Roadmap

## 0. Prototype
- [x] Sidebar with 2 clickable sessions
- [x] Claude Code displays correctly: colours, statusline, typing, scrolling, resizing
- [x] No processes left behind after the app closes

## 1. Multi-project terminal
- [x] App text, docs, code comments, and commit messages in English; short buttons in square brackets
- [x] 3-column layout with a top and bottom split
- [x] Inbox list in the left column
- [x] Tabs per session in the center column (Mandor, files, diffs), in one or two rows with a draggable divider
- [x] Plain terminal tabs in the session's folder, opened with `[+]`
- [x] Git tree tab: commit history with branch lines, click a commit to see its changes
- [x] Claude's questions enter the Inbox, and disappear once answered on its screen
- [x] `[OPEN]` dialog: everything that is waiting, one line per item, scrollable
- [x] New leader popup: accounts, projects, max workers
- [x] Leader name from its projects, can be changed
- [x] One project can use several worker accounts
- [x] Resume the last session
- [x] List of old leaders on the start screen and in the left column
- [x] Choice to reopen or close when Claude stops
- [x] `[CLOSE]` on every session in the left column, with a question if it is still open. Its background programs are stopped too
- [x] Delete old leaders from the list
- [x] Clickable button bar, F1-F4, and ^Q
- [x] Show and hide the left and right columns
- [x] Find sessions
- [x] Find files with `[F4 FIND]` and `[FIND]` in the `[FILE]` tab
- [x] Find text in files in the same popup, and open it right at the line
- [ ] Find projects
- [x] Fullscreen mode for Claude sessions
- [x] Copy text over SSH (`mandor remote`) and in shell sessions, by selecting it with the mouse

## 2. GitHub and files
- [x] List of open issues in the right column, pick some and send `[PLAN]` to the leader
- [x] Leaders read issues, PRs, diffs, and CI logs (read-only)
- [x] List of open PRs with CI, conflict, and review status, plus `[REVIEW]` `[FIX]` `[MERGE]`
- [x] Workers continue the branch of an existing PR, so that `[FIX]` works for anyone's PR
- [x] Try a real `[MERGE]` on GitHub (test repo)
- [x] The user's own git commands: pull, push, fetch, commit, and discard in the `[GIT]` tab, and a right-click menu in the git tree
- [ ] Stash, delete branch, and rebase from the git menu
- [x] Board status (Todo, WIP, and so on) in the issue list and in what leaders read. Without a board or access to it, the list looks as before
- [x] The issue list shows 20 at first with `[MORE]`, and `[STATUS]` picks one board status, kept per project
- [x] `mandor fetch`: leaders get the latest `origin/` branches through Mandor before planning, because plain `git fetch` is blocked together with push
- [x] The leader guide asks for decisions through Claude Code's question box (up to 4 at once), so the user answers one by one and sends once
- [x] The question box also appears when Claude Code shows the plan in its side panel, but only for real choices. Otherwise `[ Start ]` is enough
- [x] `[SHOW PLAN]` above Claude while the panel with its plan is closed. Recognised by the text `→ for plan` on the screen
- [x] Picked projects and `~/.mandor/leaders` are marked trusted in the used account's `.claude.json`, under Claude Code's own lock. No "Adding a new directory" or "Trust this folder?" anymore
- [x] Workers open in auto mode, also when reopened. Checked with real Claude Code: writing to the main folder and reaching GitHub are still refused
- [x] `issue move`: the leader moves issues on the project board when a worker starts, and asks the user if the status does not exist. `--assign me` also assigns the user, never anyone else
- [x] `issue new`: the leader proposes a GitHub issue with labels and board status, created after approval in the Inbox
- [x] `worker branch`: one worker does several issues in turns, each with its own branch and PR. Stopped by unsaved or unpushed work. Deleting a worker checks all its branches
- [x] Workers hang below their leader in the left column
- [x] Working sessions stand out in the left column: moving sign, `WORKING 3m`, `NEEDS ANSWER`. Read from the sign in Claude Code's title
- [x] The empty Inbox stays visible and says what it is for
- [x] Four tabs on the right for leaders and workers: FILE, GIT, GITHUB, DETAILS. Shorter names when narrow
- [x] Fuller DETAILS tab: waiting proposals, issues, branch, PR, last report with `[MORE]`, account, and folder. Leaders show their workers and projects
- [x] The first center tab is `[MANDOR]` for a leader and `[WORKER]` for a worker
- [x] Issues in progress are marked and cannot be checked. Leaders name them with `worker new --issue`, also for code in another project (`--issue-project`)
- [x] Issues show their assignee behind the status (`WIP · name +1`, the user first), and `[FIND]` finds that name
- [x] Issues in progress are listed above `[STATUS]` as `IN PROGRESS`, not filtered and not listed twice. 3 at first, the rest with `[MORE]`
- [x] `[NEW PR]`: the user makes a PR from any branch to another, with a push if needed. Title and text come from the commits
- [x] `pr new`: leaders propose a PR between two branches on GitHub, such as dev to main. The Inbox shows its commits and conflicts
- [x] `[NEW PR]`: try it on a real GitHub repository
- [x] Leaders propose edits, comments, closing, labels, and assignees of issues and PRs, plus PR reviews, drafts, CI reruns, and releases
- [x] `issue images`: leaders see the pictures of an issue or PR
- [ ] PR reviews with comments on single lines
- [ ] Try `pr rerun` on real failed CI, and a real `--reviewer`
- [x] `IN PROGRESS` leaves out issues of a stopped worker that are not WIP on the board, so that finished ones can be checked again
- [ ] Closed issues and PRs in the right column
- [x] `[GIT]` and `[FILE]` tabs in the right column: changes, file tree, coloured file contents, and diffs below the terminal
- [x] Images and PDFs open in their Mac app with `open`. Other binary files do not, because `open` can start programs
- [x] Drag to change the height of the file panel

## 3. Workers
- [x] A worktree per worker, accounts spread evenly over the checked ones
- [x] `node_modules` copied in a space-saving way (APFS clone) to the worktree, with a note if the lockfile differs
- [x] Background programs stop on quit and when a worker is deleted, including leftovers after a crash
- [x] Deleting a worker also deletes its Claude conversations
- [ ] Try installing packages from inside the worker sandbox, for branches with different packages
- [x] Worker status in the sidebar
- [x] Sandbox tested through Claude Code: commit and push refused, MCP restricted
- [x] Reopen and delete old workers from the screen, with a warning for uncommitted changes
- [x] Choose the worker's base branch in the Inbox, remembered per project
- [x] Mark workers that need the user's answer, also while their permission dialog blinks
- [x] A leader that still has workers cannot be deleted

## 4. Leader
- [x] The `mandor` command for leaders
- [x] Approval of how work is split
- [x] Permission Inbox for commit, push, and PR
- [x] Leaders read CLAUDE.md and project memory
- [x] Try creating a real PR on GitHub (test repo)
- [x] Reopened leaders no longer ask about the worktree folder (read permission is enough)
- [x] Leaders are always opened in "auto" permission mode
- [x] `worker deliver`: several commits, the push, and the PR in one proposal, approved once. One commit at a time still works, and the leader asks before the next
- [x] `[CREATE GIT]` in the Inbox for project folders without git, also those ignored by a parent project. Possible secrets are left out of the first commit
- [x] Leaders use as few workers as possible, because each one is expensive. Easy or related issues share one worker, and an extra one needs a reason
- [x] `mandor gh`: leaders can use the reading commands of `gh`, run by Mandor. Workers cannot
- [ ] Split the changes in one file over several commits
- [ ] Extra instructions from the user for all leaders
- [x] Check before a commit: Mandor runs the project's command in a sandbox, a failure keeps it out of the Inbox
- [x] Messages to a worker are held until its input box is ready, so that they are not lost and do not answer a permission dialog
- [x] `mandor --help` for old leaders, because Claude keeps the guide from when its conversation was created
- [ ] Try the check before a commit in a large project (`bun run check`): duration, RAM, and whether it passes in the sandbox

## 5. Extras
- [x] Cost and limits per account in the left column, details popup, and new leader form
- [x] Workers show the user's own statusline. The rest of the personal settings is still not loaded
- [x] Choose the worker account in the Inbox, with a warning if it is almost used up. Mandor never changes it by itself
- [x] Move a worker or leader to another account when its limit is reached. Always through the Inbox
- [x] `[ACCOUNT]` in `[DETAILS]` moves a session to another account at any time, a leader together with its workers. The popup is the approval
- [x] `[ACCOUNTS]` next to PROJECTS changes which accounts the workers of an existing leader may use, per project
- [x] A leader that switched accounts can still read the project memory of its old account. Not copied, because each account has its own memory that could clash
- [x] Leaders read the project memory of all accounts checked for the project, because accounts are picked by limits. Read only, not copied
- [x] Laptop notifications, can be turned off (F8)
- [x] `[AWAKE]`: no sleep while Claude works, on battery only from 20% up, through `caffeinate`. The display still turns off
- [x] Summary in the bottom row: `1 working · 1 needs answer · awake ·` latest news. Clickable, and cut first on narrow screens
- [x] The bottom row is never empty while a session is open: `2 waiting`, and the latest news is saved
- [x] Only one Mandor at a time per `~/.mandor`, because two would overwrite each other's saved leaders and workers
- [x] Workers that were open when Mandor closed stay in the left column as `stopped`, with `[OPEN]`
- [x] Clicking a notification opens the terminal, through `~/.mandor/Mandor.app` (from `src/notifier.applescript`)
- [x] Clicking a notification opens the Inbox, worker, or leader right away
- [ ] Reply to a leader from a notification (needs a Swift app), to be decided after trying it
- [x] Mandor runs in the background: `[D DETACH]`, and a closed window or lost SSH stops nothing. `mandor` comes back to it
- [x] Linux: worker sandbox, check before a commit with `bwrap`, and login files of `gh`, Claude, and SSH hidden from leaders and workers
- [x] Linux: leaders reach Mandor through a mailbox in their own folder, because `allowUnixSockets` is ignored there
- [x] GitHub Actions: tests on every push, and a release for Linux on a version tag. `install.sh` installs it. macOS is tested and built locally
- [ ] Linux: try a real leader and worker with a login, in "auto" permission mode
- [ ] Linux: save disk space for `node_modules`, because `ext4` cannot share file contents
- [x] Encrypted vault for logins and code on a shared computer (Linux), `mandor lock` from afar, and automatic lock when idle
- [x] Vault: also locked after quitting a Mandor that was updated while it ran
- [x] Vault: also release the copies of its mount that system services hold on WSL
- [ ] Vault: show in Mandor when locking failed, and when the installed helper is older than Mandor
- [ ] Vault: change the password, make it larger than 100 GB, and delete it
- [x] `mandor remote` and `[REMOTE]`: Mandor on another computer in its own window, connects again by itself, and can be locked from here
- [x] Notifications on the Mac from `mandor remote`, while its window is open
- [x] Images and PDFs clicked in `mandor remote` open on the Mac. Copies there are deleted after a day
- [x] `[SHARE]`: Mandor on another computer opens chosen sites through this one, for example behind a VPN. Off by default
- [x] Commands of a project (`mandor run`): approved once or every time, started by leaders or with RUN in `[DETAILS]`, output in a tab
- [ ] Leaders: call an API on `localhost`, only on ports the user approved
- [ ] Leaders: read a database with an account that can only read
- [x] RUN lists running commands first, shows at most 6 before `[MORE]`, and ignores clicks for 1 second after lines moved
- [x] Closing a leader stops the commands it runs, with everything they started, and names them in the question
- [x] Leaders may propose a deploy with `run set --ask` if the user asked and the project allows it. `run list` names shared servers and their address
- [x] `[PHONE]`: news, decisions, and answers to Claude's questions through Telegram, with a group per project
- [x] The code to scan is drawn without gaps, checked with a picture of the real Terminal, plus `[COPY LINK]` and `[COPY COMMAND]`
- [ ] Answer other questions of Claude from the phone, such as permission prompts
- [x] `[APPROVE ALL]` in the Inbox list for commits, checks, commands, and changes on GitHub. Pushes, PRs, releases, new workers, and command starts stay one by one
- [x] `[DEL]` on a leader also deletes its Claude conversations in all accounts
- [x] `mandor remote share` adds sites, `share off <site>` removes one
- [x] `mandor remote`: no empty lines above the prompt after a normal quit
- [ ] Try a worker's result before the commit: run its code on another port, approved every time
- [x] Remove a RUN command with `[DEL]`, without the leader
- [x] Images and PDFs: show `OPENING` until the Mac says that the file is open
- [ ] Browser for leaders on Linux without setting up Playwright MCP by hand
- [x] `[FILE]` lists images and PDFs in `screenshots/` and `backup/`, also when git ignores those folders
- [x] `[TERMINAL]` on the start screen, so that a new computer can be set up without a separate SSH
- [x] Create and edit files in tabs, like Zed. Unsaved ones are marked `●` and survive closing the session
- [x] `[OVERWRITE]` and `[RELOAD]` when the edited file was also changed by Claude
- [ ] Editor: multi-cursor, autocomplete, find in file, and automatic formatting
- [x] README and MIT license for the public repo

## Released in 0.3.3
- [x] No empty lines after quitting `mandor remote`
- [x] The phone gets whole tasks and commands, in several messages, and says why something must be decided on the computer
- [x] Plans on the phone with START and REVISE, also from Claude's plan mode
- [x] `[COMMANDS ON]` per project: approve new commands on the phone, but never remove their "ask every time"
- [x] Telegram waits 3 minutes (2 in another window), 10 seconds without a window, 40 seconds after a laptop was closed; `[PAUSE]`
- [x] `[LANGUAGE]` for answers of Claude and phone messages; tasks for workers in the user's language
- [x] `[LANGUAGE]` for the whole screen, and the same button names in the guide of leaders; a test finds texts without a translation
- [x] The Inbox says why `[A APPROVE ALL]` is missing

## Released in 0.3.4
- [x] RUN is grouped by project, long names are not cut, and tasks have `[RUN]` instead of `[START]`
- [x] `run set --worker`: a command that is only for one worker is removed together with it
- [x] Every stopped worker stays below its leader with `[OPEN]` and `[DEL]`; at most 3, the rest behind `[MORE]`

## Released in 0.3.5
- [x] `mandor remote` to Windows runs on its own screen, so its empty lines never reach the terminal. Last words and errors are printed after it
- [x] `[RENAME]` in `[DETAILS]`: another name for a leader. Its folder keeps the old one, because Claude finds conversations by folder

## Later
For 1 to 3 the user sees the design first.
1. Try a worker's result on another port before the commit
2. Leaders read a database with an account that can only read
3. Leaders call an API on `localhost`, only on approved ports
4. Split the changes in one file over several commits
5. Stash, delete branch, and rebase from the git menu
