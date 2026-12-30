---
name: snipe-code-quality
description: Use to list dependencies or an SBOM, check quality metrics, or plan QA cases with SNIPE-CODE.
---

# SNIPE-CODE dependencies and quality

`snipe-code inventory <path> --json` lists recorded coordinates from root lockfiles; `--cyclonedx` prints an SBOM. Inventory does not check vulnerabilities. `snipe-code quality <path> --config <file>` evaluates a metrics policy with optional `--coverage <lcov>`; it imports coverage and runs no tests. `snipe-code qa plan <path> --input <requirements.json>` produces draft test cases without executing them; `--export <new-file-outside-project>` saves the plan and `--adapter postman-cli` adds a draft collection.

To fail only on new findings, give `snipe-code quality` both `--baseline <scan.json>` and `--base-ref <git-ref>`. `--save` writes the run to history, `--json` prints it, and `--project-key <key>` keeps one identity across clones.
