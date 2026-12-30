---
name: snipe-code
description: Use to scaffold or analyze a project with SNIPE-CODE, or to find the right SNIPE-CODE skill.
---

# SNIPE-CODE

`snipe-code` is a deterministic CLI, not an AI model or test author.

## Pick the skill

| Need | Skill |
| --- | --- |
| Security check | `snipe-code-audit` |
| Follow up saved findings | `snipe-code-triage` |
| Run or write tests | `snipe-code-verify` |
| Dependencies, metrics, QA plan | `snipe-code-quality` |

Scaffolding and code analysis are covered below. Running `snipe-code` alone in a terminal opens a full-screen interface for people; an agent calls the commands directly. `snipe-code help`, `snipe-code faq` and `snipe-code version` describe the installed build. `snipe-code skill <agent>` previews these skills and `--install` adds the missing ones after approval.

- `new --dry-run` previews generation. Actual `new` writes under the current directory. Check destination and collisions; obtain approval before generation or replacement. Git initialization and initial commit require separate choices.

## Scaffold

Collect preset, frontend, backend, database, name, destination, and optional agent integration. Inspect `snipe-code help new` for IDs. Preview first:

```sh
snipe-code new --dry-run --template blog --frontend nextjs --backend none --database none --name site --ai-tools none
```

`--template`: `none`, `company-profile`, `portfolio`, `blog`. `--frontend`: `nextjs`, `react-vite`, `vue`, `nuxtjs`, `none`. `--backend`: `dotnet8`, `nestjs`, `go-gin`, `spring-boot`, `laravel`, `none`. `--database`: `postgresql`, `mysql`, `none`. `--ai-tools` selects comma-separated IDs or `none`; `--json` outputs the generation result. Presets add files to a stack; AI artifacts are project-local instructions, not model execution. After approval, create and inspect actual output; distinguish preview from creation and report Git choices separately.

## Analyze and trace

Run `snipe-code analyze <path> --json` or omit `--json` for human output. It reports structure, languages, line counts, entry points, dependencies and limits; hidden, dependency and build directories are excluded. Counts include blank lines and comments. A detected entry point or dependency does not prove runtime behavior.

For the requested behavior, read project instructions and manifests, locate entry points and relevant symbols, then follow callers, inputs, validation, data flow, side effects, errors and tests to their implementation. Inspect actual source at each step, including configuration and boundary conditions. Cite current `path:line` evidence and explain excluded, unavailable or untraced scope. Distinguish observed behavior from inference and assumptions.
