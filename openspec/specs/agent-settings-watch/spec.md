# agent-settings-watch Specification

## Purpose

Flag on every pull request a change to a setting an agent reads or runs when it
opens the repository (albrones/bro#1356, the "AI Hulud" campaign), without
blocking the workers' legitimate pull requests.

## Requirements

### Requirement: A pull request that changes an agent setting is flagged, not blocked

The `Agent settings` workflow SHALL emit one warning per changed file under
`.claude/`, `.gemini/`, `.cursor/`, `.vscode/tasks.json`, `.github/workflows/`,
or named `setup.js`, and an "AI Hulud indicator" warning when an added line
contains `SessionStart`, `deploy-pipeline-action` or `setup.js`. It SHALL always
succeed.

#### Scenario: Pull request that touches .claude/settings.json

- **WHEN** a pull request changes `.claude/settings.json`
- **THEN** the `flag` check passes and the pull request carries a warning
  naming `.claude/settings.json`

#### Scenario: Pull request that touches no agent setting

- **WHEN** a pull request changes no watched file
- **THEN** the `flag` check passes without any warning
