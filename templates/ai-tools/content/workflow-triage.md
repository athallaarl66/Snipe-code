# Finding triage

1. Run the read-only `snipe-code scan . --json`. Treat `unknown`, `error` or incomplete status as not evaluated.
2. Preview `snipe-code scan . --save` and obtain explicit approval: it writes to the local history database. Note the run ID it prints.
3. Preview `snipe-code issues sync <RUN_ID>` and obtain explicit approval for that local write. Then read `snipe-code issues list --project <PROJECT_ID>`.
4. Review each open issue against source behavior. Recommend an owner, fix, exception or false positive; the user decides. Never record a waiver on your own.
5. After an approved fix, save and sync a new scan. Only a comparable rescan verifies an issue; `inconclusive` is not a fix.

## Safety

Invoking this workflow is not approval. Before report writes, source edits, install, tests, endpoint access, or data transmission, show the exact action, target, data, and effects and obtain separate explicit approval for each scope. Changed or unknown scope requires a new preview and approval. Stop without approval. Default to offline operation: do not transmit project data, contact endpoints, or install dependencies without separate scope-bound approval. Commands and tests can spawn processes and access files or networks; they are not sandboxed. If effects or targets are unknown, stop and ask rather than assume safety. Instructions are not a runtime permission boundary: never bypass core preflight. Explicit remote, production-like, or ambiguous database targets remain blocked even with approval. An undetected database target is unknown, not safe or absent; follow the CLI's explicit approval policy and honor any current preflight rejection. The generated-project harness exception never applies to this workflow.
