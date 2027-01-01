//! Makes an approved change, but only if nothing it is based on has changed since.

use anyhow::{Result, bail};
use serde_json::{Value, json};

use super::prepare::{has_tag, names, read, same};
use super::{Act, Before, Call, Edit, Planned, Verdict};

pub fn apply(call: Call, planned: &Planned) -> Result<String> {
    let (repo, change) = (&planned.repo, &planned.change);
    let n = change.number;
    if let Act::New(pr) = &change.act {
        return super::new::apply(call, planned, pr);
    }
    if let Act::Release(r) = &change.act {
        if has_tag(call, repo, &r.tag)? {
            bail!("the tag {} exists by now, so nothing was changed", r.tag);
        }
        let body = json!({
            "tag_name": r.tag, "target_commitish": r.target, "name": r.title,
            "body": r.body, "draft": r.draft, "prerelease": r.prerelease,
        });
        let made = call("POST", &format!("repos/{repo}/releases"), Some(body))?;
        return Ok(format!("Release made: {}", address(&made)));
    }
    let (item, now) = read(call, repo, change)?;
    if let Some(what) = moved(&change.act, &planned.before, &now) {
        bail!(
            "{what} of #{n} changed on GitHub after this was proposed, so nothing was changed. \
Read it again and propose it again if it still makes sense"
        );
    }
    let issue = format!("repos/{repo}/issues/{n}");
    let pull = format!("repos/{repo}/pulls/{n}");
    let made = match &change.act {
        Act::Edit(edit) => return save(call, repo, n, &item, edit),
        Act::Comment(body) => {
            let body = json!({ "body": body });
            call("POST", &format!("{issue}/comments"), Some(body))?
        }
        Act::Close(reason) => {
            let mut body = json!({ "state": "closed" });
            if let Some(reason) = reason {
                body["state_reason"] = json!(reason);
            }
            call("PATCH", &issue, Some(body))?
        }
        Act::Reopen => call("PATCH", &issue, Some(json!({ "state": "open" })))?,
        Act::Draft(draft) => {
            let id = call("GET", &pull, None)?["node_id"].take();
            let action = match draft {
                true => "convertPullRequestToDraft",
                false => "markPullRequestReadyForReview",
            };
            let query = format!(
                "mutation($id:ID!){{{action}(input:{{pullRequestId:$id}}){{pullRequest{{isDraft}}}}}}"
            );
            let body = json!({ "query": query, "variables": { "id": id } });
            let answer = call("POST", "graphql", Some(body))?;
            if answer["data"][action]["pullRequest"]["isDraft"] != *draft {
                bail!("GitHub did not change it: {}", answer["errors"]);
            }
            item
        }
        Act::Review(verdict, body) => {
            let event = match verdict {
                Verdict::Comment => "COMMENT",
                Verdict::Approve => "APPROVE",
                Verdict::Changes => "REQUEST_CHANGES",
            };
            // For the commit that was reviewed, never for newer ones.
            let body = json!({ "commit_id": now.head, "event": event, "body": body });
            call("POST", &format!("{pull}/reviews"), Some(body))?
        }
        Act::Rerun => {
            for (done, id) in now.runs.iter().enumerate() {
                let path = format!("repos/{repo}/actions/runs/{id}/rerun-failed-jobs");
                if let Err(e) = call("POST", &path, None) {
                    bail!("{done} of {} started, then: {e:#}", now.runs.len());
                }
            }
            return Ok(format!("CI runs started again: {}.", now.runs.len()));
        }
        Act::Release(_) | Act::New(_) => unreachable!("handled above"),
    };
    Ok(format!("Done: {}", address(&made)))
}

fn address(made: &Value) -> &str {
    made["html_url"].as_str().unwrap_or_default()
}

/// What changed in the meantime, if it matters for this change.
fn moved(act: &Act, old: &Before, now: &Before) -> Option<&'static str> {
    let differs = |yes: bool, what| yes.then_some(what);
    match act {
        Act::Edit(edit) => {
            let title = edit.title.is_some() && old.title != now.title;
            let body = edit.body.is_some() && old.body != now.body;
            differs(title, "the title").or(differs(body, "the text"))
        }
        Act::Comment(_) => None,
        Act::Close(_) | Act::Reopen => differs(old.open != now.open, "the state"),
        Act::Draft(_) => differs(old.draft != now.draft, "the state"),
        Act::Review(..) => differs(old.head != now.head, "the code"),
        Act::Rerun => differs((&old.head, &old.runs) != (&now.head, &now.runs), "the CI"),
        Act::Release(_) | Act::New(_) => None,
    }
}

/// Labels and people are changed one by one in the newest lists, so that those of others stay.
fn save(call: Call, repo: &str, n: u64, item: &Value, edit: &Edit) -> Result<String> {
    let list = |now: Vec<String>, add: &[String], remove: &[String]| {
        let mut all = now;
        all.retain(|v| !remove.iter().any(|r| same(r, v)));
        for name in add {
            if !all.iter().any(|v| same(v, name)) {
                all.push(name.clone());
            }
        }
        all
    };
    let mut body = json!({});
    if let Some(title) = &edit.title {
        body["title"] = json!(title);
    }
    if let Some(text) = &edit.body {
        body["body"] = json!(text);
    }
    if !(edit.label.is_empty() && edit.unlabel.is_empty()) {
        body["labels"] = json!(list(
            names(&item["labels"], "name"),
            &edit.label,
            &edit.unlabel
        ));
    }
    if !(edit.assign.is_empty() && edit.unassign.is_empty()) {
        let now = names(&item["assignees"], "login");
        body["assignees"] = json!(list(now, &edit.assign, &edit.unassign));
    }
    let mut made = item.clone();
    if body != json!({}) {
        made = call("PATCH", &format!("repos/{repo}/issues/{n}"), Some(body))?;
    }
    if !edit.reviewer.is_empty() {
        let path = format!("repos/{repo}/pulls/{n}/requested_reviewers");
        if let Err(e) = call("POST", &path, Some(json!({ "reviewers": edit.reviewer }))) {
            bail!("asking for the review failed, everything else is saved: {e:#}");
        }
    }
    // GitHub leaves out people without an error.
    let has = names(&made["assignees"], "login");
    if let Some(name) = edit.assign.iter().find(|a| !has.iter().any(|h| same(h, a))) {
        bail!("GitHub did not assign {name}, everything else is saved");
    }
    Ok(format!("Saved: {}", address(&made)))
}
