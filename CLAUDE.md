# Workflow
* Split larger changes into self-contained PRs that each stay green. For example: mechanical
  changes such as renames or moves first, then preparatory refactors, then behaviour-preserving
  restructuring, then the behaviour change with its tests. Propose the split before cutting
  branches.

# Style
* Write in plain English: issues, PR descriptions, comments, docs, labels in diagrams, and
  identifiers in the code. Use everyday words, and in prose short sentences with one idea each.
* Keep doc comments terse; put value/edge-case details as inline comments on the exact line they
  explain.

# Consumers
Walkers is shaped by the apps that use it. When one of them needs something Walkers lacks, the gap
is Walkers work. Do not work around it in the app.

- **Wanderers** (`wanderers/`): the showcase app, a real trip journal on desktop, Android and the
  web. It uses Walkers the way an outside app would, without reaching into its internals.
- **Widnet**: a private app.
- **Rerun**: <https://github.com/rerun-io/rerun>.
