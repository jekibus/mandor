"#\(.number) \(.title)\n\(.url)\nstate: \(.state), author: \(.author.login)"
  + "\nboard status: \(([.projectItems[]?.status.name // empty | select(. != "")] | unique | join(", ")))\nlabels: \([.labels[].name] | join(", "))\nassigned: \([.assignees[].login] | join(", "))\n\n\(.body)\n"
  + ([.comments[] | "\n--- comment by \(.author.login), \(.createdAt)\n\(.body)"] | join("\n"))
