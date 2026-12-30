//! Moves issues on their project board when the leader asks.

use std::sync::mpsc::Sender;

use super::App;
use super::jobs::respond;
use crate::github::{Kind, Request};
use crate::ipc::Reply;
use crate::store::Worker;

impl App {
    /// Only for the leader's own projects. The user is not asked again: the leader follows its
    /// guide, and a status that is not on the board is refused.
    pub(super) fn move_issues(
        &mut self,
        leader: &str,
        project: &str,
        request: Request,
        reply: Sender<Reply>,
    ) {
        let path = match self.store.project_path(leader, project) {
            Ok(path) => path,
            Err(e) => return respond(&reply, Err(e)),
        };
        let board = self.github.source.board;
        let folder = path.clone();
        let job = move || board(&folder, &request);
        self.work(job, move |app, result| {
            if result.is_ok() {
                app.load(&(path, Kind::Issues));
            }
            respond(&reply, result);
        });
    }
}

/// Told to the leader when a worker starts, because it is easily forgotten.
pub(super) fn reminder(w: &Worker) -> String {
    match &w.issues {
        Some(issues) if !issues.numbers.is_empty() => {
            let numbers: Vec<_> = issues.numbers.iter().map(u64::to_string).collect();
            format!(
                "Now move the issues it starts with to the board status for work in progress, and assign \
them to the user: issue move {} --project {} --to <status> --assign me.",
                numbers.join(","),
                issues.project.display()
            )
        }
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Issues;

    #[test]
    fn reminds_only_when_there_are_issues() {
        let issues = |numbers| Worker {
            issues: Some(Issues {
                project: "/shop".into(),
                numbers,
            }),
            ..Worker::default()
        };
        let text = reminder(&issues(vec![7, 12]));
        assert!(text.ends_with("issue move 7,12 --project /shop --to <status> --assign me."));
        assert_eq!(reminder(&issues(vec![])), "");
        assert_eq!(reminder(&Worker::default()), "");
    }
}
