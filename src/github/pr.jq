"#\(.number) \(.title)\n\(.url)\nstate: \(.state), author: \(.author.login), \(.headRefName) -> \(.baseRefName)"
  + "\nmerge: \(.mergeable) \(.mergeStateStatus), review: \(.reviewDecision)\n\nCI:\n"
  + ([.statusCheckRollup[] | "\(.name // .context): \(.conclusion // .state // .status)"] | join("\n"))
  + "\n\nfiles:\n" + ([.files[] | "\(.path) +\(.additions) -\(.deletions)"] | join("\n"))
  + "\n\n\(.body)\n"
  + ([.reviews[] | "\n--- review by \(.author.login), \(.state)\n\(.body)"] | join("\n"))
  + ([.comments[] | "\n--- comment by \(.author.login), \(.createdAt)\n\(.body)"] | join("\n"))
