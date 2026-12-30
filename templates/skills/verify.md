---
name: snipe-code-verify
description: Use to run a project's declared tests and gates with SNIPE-CODE, or to write and run tests.
---

# SNIPE-CODE verify and test

- `verify` executes project-controlled commands that can install dependencies, change files, access networks or databases, or run arbitrary scripts. It is not a sandbox; `--no-install` does not make other gates safe. Inspect manifests and scripts, identify working directories, commands, database targets and possible effects, then obtain explicit approval for that scope. The CLI also requires interactive gate approval; do not bypass a block or infer approval from a preview. Unknown database targets are not proof of isolation. Stop on refusal or ambiguity. Never run against production or shared data without explicit authorization and an appropriate isolation plan.

Inspect manifests and declared commands first. With approval, run a scoped command such as `snipe-code verify <path> --only test --no-install`. Gates: `install`, `lint`, `typecheck`, `test`, `build`, `security`. `--security` includes dependency checks; `--no-install --only install` is invalid. `--json` prints a structured result. To write a verification report, use `--report json|junit|md --output <file>`; `--overwrite` permits replacement and needs approval. Do not combine `--json` with a report option.

Report each gate's actual state and command, working directory, exit status, and limitations. Exit 0 means all applicable gates passed; 1 means a gate failed; 2 is usage error; 3 means no gate ran or report write failed; 4 means incomplete due to blocked or unavailable gates. Not-applicable is not a pass. `verify` executes existing project commands; it does not author test cases.

## Test automation

1. Agree on target behavior and acceptance criteria. Trace requirements and contracts to entry points, implementation, validation, side effects and existing tests; cite source. Identify positive, negative, boundary and error cases and select unit, integration or E2E based on actual repository evidence and requested scope. Do not assume an endpoint, expected status, framework or fixture exists.
2. Inspect manifests, test configuration, existing runnable tests, scripts, fixtures and available tooling. Reuse the project's framework and conventions. Identify database targets, destructive operations, external services, network access and credentials without disclosing secrets. A local or test-named DB is not proof of isolation.
3. When the user requests and approves test edits, write minimal runnable tests with meaningful assertions tied to the contract. Preserve unrelated files. If a framework or prerequisite is missing, report it; obtain separate approval before installing or changing setup. Scaffold examples are not proof that behavior is tested.
4. Before execution, preview the exact command, working directory, affected files, DB and network risks, and cleanup or isolation plan. Obtain separate execution approval. Stop if effects or DB target remain unsafe or unknown. Use the narrowest relevant project test command or approved `snipe-code verify <path> --only test`; do not bypass CLI approval. `verify` runs existing declared tests, including newly authored tests only if their project command includes them; it is not the AI test-writing workflow.
5. Capture actual command, exit status, test counts and failures from output. Inspect failures and report skipped, blocked and unrun cases explicitly. Do not claim coverage or success from test code alone. Cite changed tests and observed evidence; disclose missing environments and residual risks.
