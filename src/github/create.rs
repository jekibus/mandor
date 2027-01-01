//! Creates an issue that a leader proposed, after the user approved it.

use crate::language::{say, t};
use std::path::Path;

use anyhow::{Context, Result, bail};
use serde::Deserialize;

use super::board::{Board, FIELD, Nodes, set};
use super::gh;

const USE: &str = "use: issue new --project <folder> --title <title> [--label <label>]... \
[--status <status> [--board <board>]] [--assign me] --body -";
/// New issues are looked at to find the board this project uses.
const RECENT: usize = 30;

const ADD: &str = "mutation($project:ID!,$issue:ID!){\
addProjectV2ItemById(input:{projectId:$project,contentId:$issue}){item{id}}}";

/// What the leader wrote.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Draft {
    pub title: String,
    pub body: String,
    pub labels: Vec<String>,
    pub status: Option<String>,
    pub board: Option<String>,
    /// Assign it to the user. Nobody else can be assigned.
    pub mine: bool,
}

/// Where the issue goes on a project board.
#[derive(Clone, Debug, PartialEq)]
pub struct Column {
    pub board: String,
    pub status: String,
    /// Project, field, and option.
    pub ids: [String; 3],
}

/// Checked, so that what the user approves is what will be created.
#[derive(Clone, Debug, PartialEq)]
pub struct Ready {
    pub draft: Draft,
    /// Name and address of the repository.
    pub repo: String,
    pub url: String,
    pub column: Option<Column>,
}

impl Draft {
    /// The project folder, and the issue.
    pub fn parse(args: &[&str]) -> Result<(String, Self)> {
        let (mut project, mut draft) = (String::new(), Self::default());
        for pair in args.chunks(2) {
            let [flag, value] = *pair else { bail!(USE) };
            let text = value.trim().to_string();
            match flag {
                "--project" => project = text,
                "--title" => draft.title = text,
                "--body" => draft.body = text,
                "--label" => draft.labels.push(text),
                "--status" => draft.status = Some(text),
                "--board" => draft.board = Some(text),
                "--assign" if value == "me" => draft.mine = true,
                "--assign" => bail!("only the user can be assigned, with --assign me"),
                _ => bail!("unknown option {flag}. {USE}"),
            }
        }
        if project.is_empty() || draft.title.is_empty() || draft.body.is_empty() {
            bail!(USE);
        }
        if draft.title.contains('\n') {
            bail!("the title must be one line");
        }
        if draft.board.is_some() && draft.status.is_none() {
            bail!("--board also needs --status");
        }
        Ok((project, draft))
    }
}

impl Ready {
    /// Everything about it except its title and body, for the Inbox.
    pub fn note(&self) -> String {
        let labels = match self.draft.labels.is_empty() {
            true => t("none").into(),
            false => self.draft.labels.join(", "),
        };
        let column = match &self.column {
            Some(c) => say!("{} on {}", c.status, c.board),
            None => t("not set").into(),
        };
        let person = if self.draft.mine {
            t("you")
        } else {
            t("nobody")
        };
        say!(
            "Repo     {}\nLabels   {}\nStatus   {}\nAssigned {}",
            self.repo,
            labels,
            column,
            person
        )
    }
}

#[derive(Debug, Deserialize)]
struct Label {
    name: String,
}

#[derive(Debug, Deserialize)]
struct Card {
    project: Board,
}

#[derive(Debug, Deserialize)]
struct Issue {
    cards: Nodes<Card>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Repo {
    name_with_owner: String,
    url: String,
    has_issues_enabled: bool,
    labels: Option<Nodes<Label>>,
    /// Boards linked to the repository, and boards its newest issues are on.
    boards: Option<Nodes<Board>>,
    issues: Option<Nodes<Issue>>,
}

/// Checks the repository, labels, and board. Changes nothing.
pub fn prepare(project: &Path, draft: &Draft) -> Result<Ready> {
    let board = format!(
        "id title closed field(name:\"{FIELD}\"){{... on ProjectV2SingleSelectField{{id options{{id name}}}}}}"
    );
    // Boards need more access, so they are only read when needed.
    let boards = match draft.status {
        None => String::new(),
        Some(_) => format!(
            "boards:projectsV2(first:20){{nodes{{{board}}}}} \
issues(first:{RECENT},orderBy:{{field:CREATED_AT,direction:DESC}}){{nodes{{\
cards:projectItems(first:5){{nodes{{project{{{board}}}}}}}}}}}"
        ),
    };
    let query = format!(
        "query=query($owner:String!,$repo:String!){{repository(owner:$owner,name:$repo){{\
nameWithOwner url hasIssuesEnabled labels(first:100){{nodes{{name}}}} {boards}}}}}"
    );
    // `gh` fills in the names of the project's own repo.
    let names = ["-F", "owner={owner}", "-F", "repo={repo}"];
    let args = [&["api", "graphql", "-f", &query][..], &names].concat();
    let args = [&args[..], &["--jq", ".data.repository"]].concat();
    let text = gh(project, &args, "")?;
    check(
        serde_json::from_str(&text).context("cannot read the repository from gh")?,
        draft,
    )
}

fn same(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

fn check(repo: Repo, draft: &Draft) -> Result<Ready> {
    if !repo.has_issues_enabled {
        bail!("issues are turned off in {}", repo.name_with_owner);
    }
    let mut draft = draft.clone();
    let known = repo.labels.map_or(Vec::new(), |l| l.nodes);
    for label in &mut draft.labels {
        let Some(found) = known.iter().find(|k| same(&k.name, label)) else {
            let names: Vec<_> = known.iter().map(|k| k.name.as_str()).collect();
            bail!(
                "there is no label \"{label}\". Available: {}",
                names.join(" | ")
            );
        };
        label.clone_from(&found.name);
    }
    let mut boards = repo.boards.map_or(Vec::new(), |b| b.nodes);
    let issues = repo.issues.map_or(Vec::new(), |i| i.nodes);
    let cards = issues.into_iter().flat_map(|i| i.cards.nodes);
    boards.extend(cards.map(|c| c.project));
    let column = match &draft.status {
        Some(status) => Some(column(boards, status, draft.board.as_deref())?),
        None => None,
    };
    Ok(Ready {
        draft,
        repo: repo.name_with_owner,
        url: repo.url,
        column,
    })
}

fn column(mut boards: Vec<Board>, status: &str, wanted: Option<&str>) -> Result<Column> {
    boards.retain(|b| !b.closed && b.field.is_some());
    boards.sort_by(|a, b| a.id.cmp(&b.id));
    boards.dedup_by(|a, b| a.id == b.id);
    if boards.is_empty() {
        bail!("this project uses no board, so leave out --status");
    }
    let titles = |all: &[Board]| {
        let titles: Vec<_> = all.iter().map(|b| b.title.as_str()).collect();
        titles.join(" | ")
    };
    let all = titles(&boards);
    if let Some(name) = wanted {
        boards.retain(|b| same(&b.title, name));
    }
    let [board] = &boards[..] else {
        bail!("choose one board with --board. Available: {all}");
    };
    let field = board.field.as_ref().context("this board has no status")?;
    let Some(option) = field.options.iter().find(|o| same(&o.name, status)) else {
        let names: Vec<_> = field.options.iter().map(|o| o.name.as_str()).collect();
        bail!(
            "{} has no status \"{status}\". Available: {}",
            board.title,
            names.join(" | ")
        );
    };
    Ok(Column {
        board: board.title.clone(),
        status: option.name.clone(),
        ids: [&board.id, &field.id, &option.id].map(String::clone),
    })
}

/// If only the board fails, the issue exists, and the answer says so.
pub fn create(project: &Path, ready: &Ready) -> Result<String> {
    let draft = &ready.draft;
    let title = format!("--title={}", draft.title);
    let mut args = vec!["issue", "create", "--repo", &ready.url, &title];
    args.extend(["--body-file", "-"]);
    // Quoted, because `gh` splits labels at commas.
    let quote = |l: &String| format!("--label=\"{}\"", l.replace('"', "\"\""));
    let labels: Vec<_> = draft.labels.iter().map(quote).collect();
    args.extend(labels.iter().map(String::as_str));
    if draft.mine {
        args.extend(["--assignee", "@me"]);
    }
    let out = gh(project, &args, &draft.body)
        .context("the issue may still exist, so check the issue list before trying again")?;
    let url = out.lines().last().unwrap_or_default().trim();
    let made = format!("Issue created: {url}");
    let Some(column) = &ready.column else {
        return Ok(made);
    };
    Ok(match place(project, url, column) {
        Ok(()) => format!("{made}, {} on {}.", column.status, column.board),
        Err(e) => format!(
            "{made}. Do NOT create it again. Setting {} on {} failed, tell the user: {e:#}",
            column.status, column.board
        ),
    })
}

fn place(project: &Path, url: &str, column: &Column) -> Result<()> {
    let args = ["issue", "view", url, "--json", "id", "--jq", ".id"];
    let issue = gh(project, &args, "")?;
    let [board, field, option] = &column.ids;
    let query = format!("query={ADD}");
    let ids = [format!("project={board}"), format!("issue={issue}")];
    let args = ["api", "graphql", "-f", &query, "-f", &ids[0], "-f", &ids[1]];
    let args = [&args[..], &["--jq", ".data.addProjectV2ItemById.item.id"]].concat();
    let item = gh(project, &args, "")?;
    set(project, [board, &item, field, option])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo() -> Repo {
        let board = |id: &str, title: &str, closed: bool| {
            format!(
                r#"{{"id":"{id}","title":"{title}","closed":{closed},"field":{{"id":"field","options":[
                {{"id":"1","name":"Todo"}},{{"id":"2","name":"WIP"}}]}}}}"#
            )
        };
        let (work, old) = (board("b1", "Work", false), board("b0", "Old", true));
        let text = format!(
            r#"{{"nameWithOwner":"me/shop","url":"https://example.invalid/me/shop","hasIssuesEnabled":true,
            "labels":{{"nodes":[{{"name":"Bug"}},{{"name":"fix"}}]}},"boards":{{"nodes":[{old}]}},
            "issues":{{"nodes":[{{"cards":{{"nodes":[{{"project":{work}}}]}}}},{{"cards":{{"nodes":[{{"project":{work}}}]}}}}]}}}}"#
        );
        serde_json::from_str(&text).unwrap()
    }

    fn draft(more: &[&str]) -> Result<Draft> {
        let args = ["--project", "shop", "--title", "Wrong sum", "--body", "x"];
        Draft::parse(&[&args[..], more].concat()).map(|(_, draft)| draft)
    }

    #[test]
    fn finds_labels_and_the_board_the_project_uses() {
        let wanted = draft(&["--label", "bug", "--status", "todo"]).unwrap();
        let ready = check(repo(), &wanted).unwrap();
        assert_eq!(ready.column.as_ref().unwrap().ids, ["b1", "field", "1"]);
        assert_eq!(
            ready.note(),
            "Repo     me/shop\nLabels   Bug\nStatus   Todo on Work\nAssigned nobody"
        );
        let error = |more: &[&str]| {
            let error = check(repo(), &draft(more).unwrap()).unwrap_err();
            error.to_string()
        };
        assert!(error(&["--label", "x"]).ends_with("Available: Bug | fix"));
        assert!(error(&["--status", "Doing"]).ends_with("Available: Todo | WIP"));
        assert!(error(&["--status", "Todo", "--board", "Old"]).ends_with("Available: Work"));
        let mut none = repo();
        none.issues = None;
        let error = check(none, &wanted).unwrap_err().to_string();
        assert!(error.contains("no board"), "{error}");
    }

    #[test]
    fn refuses_incomplete_issues() {
        assert!(draft(&["--assign", "me"]).unwrap().mine);
        for wrong in [
            &["--assign", "ana"][..],
            &["--board", "Work"],
            &["--title", "a\nb"],
            &["--title", " "],
            &["--state", "closed"],
            &["--label"],
        ] {
            assert!(draft(wrong).is_err(), "{wrong:?}");
        }
    }
}
