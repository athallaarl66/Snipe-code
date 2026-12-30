---
name: snipe-code-audit
description: Use to check a project for security problems with SNIPE-CODE (scan, gate, SARIF, reports).
---

# SNIPE-CODE security check

- `analyze` and default `scan` are read-only. `scan --save` writes local history. `--snapshot` selects an input, not a network refresh.
- `audit` writes `Audit_Report` files in the target and may replace existing reports, including with `--json`. Obtain approval for formats and destination first.

Start with `snipe-code scan <path> --json` for an offline scan without report export. Review each relevant finding against referenced source and execution context; identify input, sink, preconditions, impact and uncertainty. A heuristic finding is not proof of exploitability; no findings is not proof of security. Never reproduce secrets in citations.

Findings are heuristic leads. The line rules read one line at a time, and SAST analysis covers Rust only; other languages report `unknown`. Report `unknown`, `error`, `stale` and unsupported states as not evaluated, never as clean.

`snipe-code scan <path> --gate source|dependencies|all --json` adds a decision: exit 0 pass, 1 high or critical finding, 4 incomplete, 2 usage error, 3 runtime error. Exit 4 is not a pass. Dependency advisories need `--snapshot <file|dir>` and cover only npm `package-lock.json` v3. `snipe-code advisory refresh` creates that snapshot by sending package names and versions to the network; run it only after explicit approval. Use the same `--project-key <key>` on every clone of one project, and never reuse a key across projects.

`snipe-code export <scan.json> --format md,pdf,docx,sarif --output <dir>` writes reports from a saved JSON without rescanning. SARIF holds source findings only, so an empty SARIF file does not mean the gate passed.

If the user needs reports and approves writes, use `snipe-code audit <path> --export md,pdf,docx` with only requested comma-separated formats. Without `--export`, interactive mode asks for formats and non-interactive mode defaults to Markdown. `--json` prints structured output but still writes reports. Check actual exit status and resulting paths; distinguish this legacy report from verify reports.
