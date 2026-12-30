//! Moves issues to another status on their project board, for the leader.

use std::path::Path;

use anyhow::{Context, Result, bail};
use serde::Deserialize;

use super::gh;

/// Built-in name of the field that decides the column of a card.
const FIELD: &str = "Status";

const MOVE: &str = "mutation($project:ID!,$item:ID!,$field:ID!,$option:String!){\
updateProjectV2ItemFieldValue(input:{projectId:$project,itemId:$item,fieldId:$field,\
value:{singleSelectOptionId:$option}}){projectV2Item{id}}}";

#[derive(Debug, Deserialize)]
struct Choice {
    id: String,
    name: String,
}

#[derive(Debug, Deserialize)]
struct Field {
    id: String,
    options: Vec<Choice>,
}

#[derive(Debug, Deserialize)]
struct Board {
    id: String,
    title: String,
    closed: bool,
    field: Option<Field>,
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

#[derive(Debug, PartialEq)]
struct Move {
    number: u64,
    /// Project, item, field, and option.
    ids: [String; 4],
    text: String,
}

/// Everything is checked first, so a wrong status moves nothing.
pub fn move_issues(project: &Path, numbers: &[u64], status: &str) -> Result<String> {
    let cards: Result<Vec<_>> = numbers
        .iter()
        .map(|n| Ok((*n, cards(project, *n)?)))
        .collect();
    let (moves, mut lines) = plan(&cards?, status)?;
    for Move { number, ids, text } in moves {
        let [project_id, item, field, option] = &ids;
        let query = format!("query={MOVE}");
        let ids = [
            format!("project={project_id}"),
            format!("item={item}"),
            format!("field={field}"),
            format!("option={option}"),
        ];
        let mut args = vec!["api", "graphql", "-f", &query];
        args.extend(ids.iter().flat_map(|id| ["-f", id.as_str()]));
        lines.push(match gh(project, &args, "") {
            Ok(_) => format!("#{number}: moved, {text}"),
            Err(e) => format!("#{number}: NOT moved, {text}: {e:#}"),
        });
    }
    Ok(lines.join("\n"))
}

fn cards(project: &Path, number: u64) -> Result<Vec<Card>> {
    let query = format!(
        "query=query($owner:String!,$repo:String!,$number:Int!){{\
repository(owner:$owner,name:$repo){{issue(number:$number){{projectItems(first:20){{nodes{{id \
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
        ".data.repository.issue.projectItems.nodes",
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
}
