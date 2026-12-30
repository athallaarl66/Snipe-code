---
name: snipe-code-triage
description: Use to follow up saved SNIPE-CODE findings with history, issues, owners, waivers, dashboard.
---

# SNIPE-CODE finding triage

These commands write to the local history database or to new files, so get approval first.

1. `snipe-code scan <path> --save` stores a run; `snipe-code history list` shows run and project IDs; `snipe-code history export <run-id> --output <new.json>` writes its JSON.
2. `snipe-code issues sync <run-id> --sla-days 30` imports the run. Sync runs in time order.
3. `snipe-code issues list --project <project-id>` shows status. `snipe-code issues assign <id> <owner>` and `snipe-code issues start <id>` record work.
4. `snipe-code issues exception <id> --until <YYYY-MM-DD> --reason <reason>` and `snipe-code issues false-positive <id> --until <YYYY-MM-DD> --reason <reason>` are decisions for the user, not the agent. Run `snipe-code help issues` for the allowed reasons.
5. An issue becomes verified only after a comparable rescan. `inconclusive` is not a fix. Finding identity uses line numbers and the rule version, so moved code or an upgraded tool can open a second issue for the same defect.
6. `snipe-code issues list` also filters with `--status open|in-progress|exception|false-positive|verified` and `--overdue`. `snipe-code issues notify --project <project-id>` prints overdue issues and exits nonzero when there are any. `snipe-code issues audit <id>` shows the decision history.
7. `snipe-code history show <run-id>` prints one stored run. `snipe-code history delete <project-id> --dry-run` previews permanent removal and prints a token; run `snipe-code history delete <project-id> --confirm <token>` only after the user approves that exact project.
8. `snipe-code dashboard <scan.json> --output <new.html> --previous <older.json>` writes an offline HTML report.
