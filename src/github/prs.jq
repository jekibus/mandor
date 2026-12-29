.[] | "#\(.number) \(.title) by \(.author.login), \(.headRefName) -> \(.baseRefName)"
  + (if .isDraft then ", draft" else "" end)
  + ", review: \(.reviewDecision), CI: "
  + ([.statusCheckRollup[] | .conclusion // .state // .status] | group_by(.) | map("\(length) \(.[0])") | join(", "))
