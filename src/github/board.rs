//! Moves issues to another status on their project board and assigns them, for the leader.

use std::path::Path;

use anyhow::{Context, Result, bail};
use serde::Deserialize;

use super::gh;

/// Built-in name of the field that decides the column of a card.
pub(super) const FIELD: &str = "Status";

const MOVE: &str = "mutation($project:ID!,$item:ID!,$field:ID!,$option:String!){\
updateProjectV2ItemFieldValue(input:{projectId:$project,itemId:$item,fieldId:$field,\
value:{singleSelectOptionId:$option}}){projectV2Item{id}}}";

#[derive(Debug, Deserialize)]
pub(super) struct Choice {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Deserialize)]
pub(super) struct Field {
    pub id: String,
    pub options: Vec<Choice>,
}

#[derive(Debug, Deserialize)]
pub(super) struct Board {
    pub id: String,
    pub title: String,
    pub closed: bool,
    pub field: Option<Field>,
}

#[derive(Debug, Deserialize)]
struct Value {
    name: String,
}

/// One issue on one board.
#[derive(Debug, Deserialize)]
struct Card {
    id: String,
    project: Board,
    status: Option<Value>,
}

#[derive(Debug, Deserialize)]
pub(super) struct Nodes<T> {
    pub nodes: Vec<T>,
}

#[derive(Debug, Deserialize)]
struct Person {
    login: String,
}

#[derive(Debug, Deserialize)]
struct Issue {
    assignees: Nodes<Person>,
    cards: Nodes<Card>,
}

#[derive(Debug, Deserialize)]
struct Repository {
    issue: Issue,
}

#[derive(Debug, Deserialize)]
struct Answer {
    viewer: Person,
    repository: Repository,
}

#[derive(Debug, PartialEq)]
struct Move {
    number: u64,
    /// Project, item, field, and option.
    ids: [String; 4],
    text: String,
}

/// What the leader asks for.
#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    pub numbers: Vec<u64>,
    pub status: String,
    pub assign: Assign,
}

/// Only the user can be assigned, nobody else.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Assign {
    No,
    /// Refused if someone else already has the issue.
    Me,
    /// Also next to someone else, after the user agreed.
    AlsoMe,
}

/// Everything is checked first, so a wrong status or an issue of someone else changes nothing.
pub fn move_issues(project: &Path, request: &Request) -> Result<String> {
    let read = |n: &u64| Ok((*n, read(project, *n)?));
    let answers: Result<Vec<_>> = request.numbers.iter().map(read).collect();
    let (mut issues, mut people) = (Vec::new(), Vec::new());
    for (number, answer) in answers? {
        let me = answer.viewer.login;
        let Repository { issue } = answer.repository;
        let logins = issue.assignees.nodes.into_iter().map(|p| p.login);
        people.push((number, me, logins.collect()));
        issues.push((number, issue.cards.nodes));
    }
    let (moves, mut lines) = plan(&issues, &request.status)?;
    let assign = to_assign(&people, request.assign)?;
    for Move { number, ids, text } in moves {
        lines.push(match set(project, ids.each_ref().map(String::as_str)) {
            Ok(()) => format!("#{number}: moved, {text}"),
            Err(e) => format!("#{number}: NOT moved, {text}: {e:#}"),
        });
    }
    for number in assign {
        let id = number.to_string();
        let args = ["issue", "edit", &id, "--add-assignee", "@me"];
        lines.push(match gh(project, &args, "") {
            Ok(_) => format!("#{number}: assigned to the user"),
            Err(e) => format!("#{number}: NOT assigned: {e:#}"),
        });
    }
    Ok(lines.join("\n"))
}

/// Set the status of a card. `ids`: project, item, field, and option.
pub(super) fn set(project: &Path, ids: [&str; 4]) -> Result<()> {
    let query = format!("query={MOVE}");
    let names = ["project", "item", "field", "option"];
    let ids: Vec<_> = names
        .iter()
        .zip(ids)
        .map(|(n, id)| format!("{n}={id}"))
        .collect();
    let mut args = vec!["api", "graphql", "-f", &query];
    args.extend(ids.iter().flat_map(|id| ["-f", id.as_str()]));
    gh(project, &args, "").map(drop)
}

/// Issues the user does not have yet. Each one comes with the user's login and who has it now.
fn to_assign(people: &[(u64, String, Vec<String>)], assign: Assign) -> Result<Vec<u64>> {
    if assign == Assign::No {
        return Ok(Vec::new());
    }
    let new: Vec<_> = people
        .iter()
        .filter(|(_, me, has)| !has.contains(me))
        .collect();
    if let Some((number, _, has)) = new.iter().find(|(_, _, has)| !has.is_empty())
        && assign == Assign::Me
    {
        bail!(
            "Nothing was changed: #{number} is already assigned to {}. Ask the user with \
AskUserQuestion what to do. If the user wants to work on it too, use --assign also-me.",
            has.join(", ")
        );
    }
    Ok(new.iter().map(|(number, ..)| *number).collect())
}

fn read(project: &Path, number: u64) -> Result<Answer> {
    let query = format!(
        "query=query($owner:String!,$repo:String!,$number:Int!){{viewer{{login}} \
repository(owner:$owner,name:$repo){{issue(number:$number){{assignees(first:20){{nodes{{login}}}} \
cards:projectItems(first:20){{nodes{{id \
project{{id title closed field(name:\"{FIELD}\"){{... on ProjectV2SingleSelectField{{id options{{id name}}}}}}}} \
status:fieldValueByName(name:\"{FIELD}\"){{... on ProjectV2ItemFieldSingleSelectValue{{name}}}}}}}}}}}}}}"
    );
    let number = format!("number={number}");
    // `gh` fills in the names of the project's own repo.
    let args = [
        "api",
        "graphql",
        "-f",
        &query,
        "-F",
        "owner={owner}",
        "-F",
        "repo={repo}",
        "-F",
        &number,
        "--jq",
        ".data",
    ];
    let text = gh(project, &args, "")?;
    serde_json::from_str(&text).context("cannot read the board from gh")
}

/// What to move, and a line for every issue that stays where it is.
fn plan(issues: &[(u64, Vec<Card>)], status: &str) -> Result<(Vec<Move>, Vec<String>)> {
    let (mut moves, mut lines) = (Vec::new(), Vec::new());
    for (number, cards) in issues {
        let mut known = Vec::new();
        let mut found = false;
        for card in cards.iter().filter(|c| !c.project.closed) {
            let Some(field) = &card.project.field else {
                continue;
            };
            let same = |name: &str| name.trim().to_lowercase() == status.trim().to_lowercase();
            let Some(option) = field.options.iter().find(|o| same(&o.name)) else {
                known.extend(field.options.iter().map(|o| o.name.as_str()));
                continue;
            };
            found = true;
            let board = &card.project.title;
            let old = card.status.as_ref().map_or("no status", |s| &s.name);
            if old == option.name {
                lines.push(format!("#{number}: already in {old} on {board}"));
                continue;
            }
            moves.push(Move {
                number: *number,
                ids: [&card.project.id, &card.id, &field.id, &option.id].map(String::clone),
                text: format!("{old} -> {} on {board}", option.name),
            });
        }
        if !found && known.is_empty() {
            lines.push(format!(
                "#{number}: not on a project board, nothing to move"
            ));
        } else if !found {
            bail!(
                "Nothing was moved: the board of #{number} has no status \"{status}\". If one of these is \
only another name for it, such as In Progress for WIP, use that. Otherwise ask the user with \
AskUserQuestion which one to use. Available: {}",
                known.join(" | ")
            );
        }
    }
    Ok((moves, lines))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(status: &str, closed: bool) -> Card {
        let text = format!(
            r#"{{"id":"item","status":{status},"project":{{"id":"board","title":"Work","closed":{closed},
            "field":{{"id":"field","options":[{{"id":"1","name":"Todo"}},{{"id":"2","name":"WIP"}}]}}}}}}"#
        );
        serde_json::from_str(&text).unwrap()
    }

    #[test]
    fn moves_only_to_a_status_that_exists() {
        let todo = r#"{"name":"Todo"}"#;
        let issues = [
            (1, vec![card(todo, false)]),
            (2, vec![card(r#"{"name":"WIP"}"#, false)]),
            (3, vec![card("null", false), card(todo, true)]),
            (4, vec![]),
        ];
        let (moves, lines) = plan(&issues, "wip").unwrap();
        let texts: Vec<_> = moves.iter().map(|m| (m.number, m.text.as_str())).collect();
        assert_eq!(
            texts,
            [(1, "Todo -> WIP on Work"), (3, "no status -> WIP on Work")]
        );
        assert_eq!(moves[0].ids, ["board", "item", "field", "2"]);
        assert_eq!(
            lines,
            [
                "#2: already in WIP on Work",
                "#4: not on a project board, nothing to move"
            ]
        );
        let error = plan(&issues, "Doing").unwrap_err().to_string();
        assert!(error.contains("Nothing was moved") && error.ends_with("Available: Todo | WIP"));
    }

    #[test]
    fn assigns_only_the_user() {
        let has = |names: &[&str]| names.iter().map(|n| n.to_string()).collect();
        let people = [
            (1, "me".to_string(), has(&[])),
            (2, "me".to_string(), has(&["me", "ana"])),
        ];
        assert_eq!(to_assign(&people, Assign::Me).unwrap(), [1]);
        assert!(to_assign(&people, Assign::No).unwrap().is_empty());
        let taken = [(3, "me".to_string(), has(&["ana"]))];
        let error = to_assign(&taken, Assign::Me).unwrap_err().to_string();
        assert!(error.contains("#3 is already assigned to ana"));
        assert_eq!(to_assign(&taken, Assign::AlsoMe).unwrap(), [3]);
    }
}
