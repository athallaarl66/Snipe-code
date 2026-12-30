# SNIPE-CODE CLI

[![CI](https://github.com/athallaarl66/Snipe-code/actions/workflows/ci.yml/badge.svg)](https://github.com/athallaarl66/Snipe-code/actions/workflows/ci.yml)[![XERJ Corpus Hub contributor](https://hub.xerj.org/contributors/athallaarl66/badge.svg)](https://hub.xerj.org/contributors/athallaarl66)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)


SNIPE-CODE is a command-line tool for developers. It can:

- create a new project (Next.js, Vue, NestJS, Laravel, Go, Spring Boot, .NET and more)
- explain what an existing project is made of
- look for security problems such as hardcoded secrets and SQL built from strings
- list dependencies, check quality metrics, and run the project's own tests
- keep a local record of findings so you can assign and follow them up

It works offline and needs no account or API key. Its security checks are heuristics:
a clean result does not prove that a project is safe.

![SNIPE-CODE full-screen interface](assets/tui-demo.gif)

[Install](#install) · [First steps](#first-steps) · [Interface tutorial](#tutorial-the-full-screen-interface) ·
[Export a report](#tutorial-export-a-report) ·
[AI agent tutorial](#tutorial-use-it-from-your-ai-agent) · [All commands](#commands)

The current version is `0.7.0`; see [CHANGELOG.md](CHANGELOG.md).

## Install

Pick one. Every option gives you the same tool.

| Option | Good when | Needs |
| --- | --- | --- |
| [1. Ask an AI agent](#1-ask-an-ai-agent) | you use Claude Code, Codex, OpenCode or similar | an agent that can run commands |
| [2. Download the zip or tar.gz](#2-download-the-zip-or-targz) | you want to do it by hand | nothing |
| [3. Install script](#3-install-script) | you want one script to do it | a terminal |
| [4. cargo install](#4-cargo-install) | you already use Rust | Rust |
| [5. Build from source](#5-build-from-source) | you want changes that are not released yet | Rust toolchain and Git |
| [6. Container](#6-container) | you prefer not to install anything | Docker |

### 1. Ask an AI agent

Paste this into your agent. Read the commands it proposes before you approve them.

```text
Install SNIPE-CODE from https://github.com/athallaarl66/Snipe-code.
Read the Install section of its README first. Build from source if Rust is
available, otherwise download the release archive for my operating system and
check its SHA-256 file. Put the binary in a folder on my PATH. Show me each
command before running it, then run "snipe-code version" to confirm.
```

### 2. Download the zip or tar.gz

Open the [releases page](https://github.com/athallaarl66/Snipe-code/releases/latest)
and download the file for your computer:

| Computer | File ends with |
| --- | --- |
| Windows (64-bit) | `x86_64-pc-windows-msvc.zip` |
| Linux (64-bit) | `x86_64-unknown-linux-gnu.tar.gz` |
| Mac with Apple silicon | `aarch64-apple-darwin.tar.gz` |
| Mac with Intel | `x86_64-apple-darwin.tar.gz` |

Each file has a matching `.sha256` file for checking the download.

**Windows**, in PowerShell, from the folder you downloaded into:

```powershell
$zip = "snipe-code-v0.7.0-x86_64-pc-windows-msvc.zip"
$dir = "$env:LOCALAPPDATA\Programs\snipe-code"

# Compare this with the text inside the .sha256 file
(Get-FileHash $zip -Algorithm SHA256).Hash.ToLower()

Expand-Archive $zip -DestinationPath $dir -Force
# The zip holds a subfolder; move its files up
Copy-Item "$dir\stage-*\*" $dir -Force
Remove-Item "$dir\stage-*" -Recurse

# Add the folder to your PATH, once
$path = [Environment]::GetEnvironmentVariable("Path", "User")
if ($path -notlike "*$dir*") {
  [Environment]::SetEnvironmentVariable("Path", "$path;$dir", "User")
}
```

Open a new terminal and run `snipe-code version`. You can also extract the zip with
File Explorer (right-click, **Extract All**); `snipe-code.exe` is inside the
`stage-x86_64-pc-windows-msvc` folder.

**Linux and macOS:**

```bash
file=snipe-code-v0.7.0-x86_64-unknown-linux-gnu.tar.gz   # use your file name
sha256sum "$file"        # on macOS: shasum -a 256 "$file"
mkdir -p ~/.local/bin
tar -xzf "$file" -C ~/.local/bin ./snipe-code
~/.local/bin/snipe-code version
```

If `snipe-code` is not found afterwards, add `export PATH="$HOME/.local/bin:$PATH"`
to your shell profile. macOS may block a downloaded binary; if you have checked the
file and trust it, run `xattr -d com.apple.quarantine ~/.local/bin/snipe-code`.

### 3. Install script

This needs no Rust toolchain. The script downloads the release, checks its SHA-256
checksum (and its cosign signature when
`cosign` is installed), then copies the binary. Read it before running it.

Linux and macOS:

```bash
curl -fsSL -o install.sh https://raw.githubusercontent.com/athallaarl66/Snipe-code/main/install.sh
less install.sh
bash ./install.sh
```

Windows PowerShell:

```powershell
Invoke-WebRequest -Uri https://raw.githubusercontent.com/athallaarl66/Snipe-code/main/install.ps1 -OutFile .\install.ps1
Get-Content .\install.ps1
.\install.ps1
```

It installs to `~/.local/bin`, or `%LOCALAPPDATA%\Programs\snipe-code` on Windows,
and prints a PATH hint. `SNIPE_INSTALL_VERSION` and `SNIPE_INSTALL_DIR` change the
version and folder. If PowerShell blocks the script, use option 2.

### 4. cargo install

```bash
cargo install snipe-code --locked
```

Keep `--locked`. Without it the dependency versions are resolved again and the
install fails on a withdrawn `zip` release.

### 5. Build from source

With Rust installed, one command builds the newest code:

```bash
cargo install --git https://github.com/athallaarl66/Snipe-code --locked snipe-code
```

Or clone first if you want the source:

```bash
git clone https://github.com/athallaarl66/Snipe-code.git
cd Snipe-code
cargo install --path . --locked
```

The binary goes to `~/.cargo/bin` (`%USERPROFILE%\.cargo\bin` on Windows), which the
Rust installer adds to your PATH. To try it without installing, run
`cargo run --release`. To update later, run `git pull` and the install command again
with `--force`.

### 6. Container

```bash
docker run --rm -v "$PWD:/work" -w /work ghcr.io/athallaarl66/snipe-code:latest scan .
```

### Uninstall

Delete the binary you copied, or run `cargo uninstall snipe-code`. Saved scan history
stays in the folder described under [history](#audit-security-scan).

## First steps

Go to a project folder and run:

```bash
snipe-code
```

This opens a full-screen interface. Choose an action on the left, fill the fields on
the right, and press Enter or click **Run**. Press `?` for the guide.

The same things work as plain commands:

```bash
snipe-code analyze .          # what is in this project
snipe-code scan .             # look for security problems, changes nothing
snipe-code new --dry-run      # preview a new project
snipe-code help               # everything else
```

To let your AI agent use the tool, install its instructions once:

```bash
snipe-code skill claude --install   # or codex, opencode, hermes, cursor, ...
```

Then ask the agent, for example, "use snipe-code to check this project". See
[Global AI skill](#global-ai-skill) for every agent.

`verify` runs your project's own commands and `audit` writes files into it, so read
[what each command writes](#where-each-command-runs-and-what-it-writes) before using
those two.

## Tutorial: the full-screen interface

The recording at the top of this page uses a small sample project with a hardcoded key, a SQL query built from
user input, and an unsafe `v-html`. To follow along, open a terminal in your own project
and run `snipe-code`.

1. **Look around.** Choose **Analyze** and press Enter twice. You see the languages,
   structure and dependencies. Nothing is changed.
2. **Scan.** Press Esc to go back to the action list, then `/`, type `scan` and press
   Enter. Move to **Save to history**, press Right to set it to `yes`, then press Enter.
3. **Read the findings.** Up and Down move through them. The panel below shows the file,
   line and description of the selected one.
4. **Open the history.** Press Esc, choose **List saved scans**, press Enter, then press
   Enter on your scan. Its IDs are now filled into the other forms.
5. **Track the findings.** Choose **Sync a saved scan** and run it. Then run
   **List issues**. Press Enter on an issue to reuse its ID in **Assign owner**,
   **Start work** or **Mark false positive**.
6. **Fix and check again.** After fixing the code, scan with **Save to history** and
   sync the new scan. Issues whose finding is gone become `verified` when the two
   scans can be compared.

Press `q` in the action list to quit.

| Key or action | What it does |
| --- | --- |
| Up, Down | Move |
| Enter | Open an action, run it, or pick a result row |
| Left, Right | Change a choice |
| `/` | Search the actions |
| Esc | Go back, or cancel a running command |
| `q`, Ctrl+C | Quit |
| Mouse | Click actions, fields and **Run**; scroll with the wheel |

### What every action is for

Most people only need **Analyze**, **Scan** and, to follow findings up, **List saved
scans**, **Sync a saved scan** and **List issues**. The rest can wait until you need it.
The interface shows the same two lines above each form.

| Group | Action | Use it to | Result |
| --- | --- | --- | --- |
| Project | New project wizard | Start a new project from a template | A new folder here |
| Project | Analyze | Learn what a project is made of | Text on screen |
| Project | Inventory and SBOM | List the libraries a project uses | Text on screen |
| Security | Scan | Find security problems in the code | Table on screen |
| Security | Dashboard (HTML) | Make a report to open in a browser | The HTML file you name |
| Security | Export report | Make a PDF, Word, Markdown or SARIF | Folder you name |
| Security | Legacy audit (writes) | Old scan. Writes into your project | Project folder |
| Quality | Verify (runs commands) | Run your tests and build. Asks first | Terminal |
| Quality | Quality metrics gate | Check code against your own limits | Text on screen |
| Quality | QA test plan | Draft test cases from requirements | Text or new file |
| History | List saved scans | See the scans you saved | Table on screen |
| History | Show a scan | Open one saved scan | Table on screen |
| History | Export scan JSON | Needed before Dashboard or Export | JSON file |
| History | Delete project: preview | See what deleting would remove | Text on screen |
| History | Delete project: confirm | Delete saved scans for good | Text on screen |
| Issues | Sync a saved scan | Turn findings into a to-do list | List issues |
| Issues | List issues | See what still needs fixing | Table on screen |
| Issues | Overdue check | See what is past its deadline | Table or text on screen |
| Issues | Assign owner | Say which team fixes an issue | List issues |
| Issues | Start work | Mark that someone is fixing it | List issues |
| Issues | Record exception | Accept a risk until a date | Decision history |
| Issues | Mark false positive | Dismiss a wrong finding for a while | Decision history |
| Issues | Decision history | See who decided what, and when | Text or table on screen |
| Help | Install AI skills | Teach your AI agent this tool | Agent skill folder |
| Help | Help | Command reference | Text on screen |
| Help | FAQ | Common questions | Text on screen |
| Help | Version | Installed version | Text on screen |

### Where to see the results

| Result | In the interface | As a command | Saved where |
| --- | --- | --- | --- |
| Findings of a scan | **Scan** shows a table | `snipe-code scan .` | nowhere, unless you save it |
| Saved scans | **List saved scans**, **Show a scan** | `snipe-code history list` | local database |
| Issues, owners, deadlines | **List issues**, **Decision history** | `snipe-code issues list` | local database |
| Web page report | **Export scan JSON**, then **Dashboard (HTML)** | see below | the HTML file you name |
| PDF, Word, Markdown, SARIF | **Export scan JSON**, then **Export report** | `snipe-code export` | the folder you name |

To get a report you can open in a browser:

```bash
snipe-code scan . --save
snipe-code history list                                   # copy the run ID
snipe-code history export <run-id> --output scan.json
snipe-code dashboard scan.json --output report.html
```

Then open `report.html` yourself, for example by double-clicking it. It works without
a server or internet. It shows the findings of that scan, not the owners or status of
issues; see those with **List issues**.

The local database is in `%LOCALAPPDATA%\snipe-code` on Windows,
`~/Library/Application Support/snipe-code` on macOS and `~/.local/share/snipe-code`
on Linux. It stays on your computer and is not shared with teammates.

## Tutorial: export a report

A report is made from a saved scan, in two steps: copy the scan to a JSON file, then
turn that file into the format you want.

In the interface:

1. Run **Scan** with **Save to history** set to `yes`.
2. Choose **List saved scans**, press Enter, then press Enter on your scan.
3. Choose **Export scan JSON**, type a new file name such as `scan.json`, press Enter.
4. For a web page: choose **Dashboard (HTML)**, type `report.html` as the new HTML
   file, press Enter. Then open that file in a browser.
5. For documents: choose **Export report**, set the format to any of
   `md,pdf,docx,sarif`, type an output folder that already exists (`.` is the
   current folder), press Enter.

The scan JSON file name is filled in for you in steps 4 and 5.

The same with commands:

```bash
snipe-code scan . --save
snipe-code history list                                  # copy the run ID
snipe-code history export <run-id> --output scan.json
snipe-code dashboard scan.json --output report.html
mkdir reports
snipe-code export scan.json --format md,pdf,docx,sarif --output reports
```

Existing files are never overwritten: delete the old report or choose another name or
folder. In Windows PowerShell 5.1, do not create the JSON with `scan --json > file`,
because `>` writes UTF-16 there. Use `history export` as above.

## Using it offline

SNIPE-CODE itself does not send your code anywhere.

| Works without internet | Needs or may use internet |
| --- | --- |
| Analyze, Inventory, Scan, Quality, QA plan | `advisory refresh` (sends package names and versions to OSV) |
| History, Issues, Dashboard, Export | **Verify**, because your project commands such as `npm install` run |
| New project (the files), Install AI skills | Installing the dependencies of a new project |

To check dependencies for known problems, run `snipe-code advisory refresh . --cache
advisories --yes` once while online. After that, `snipe-code scan . --snapshot
advisories` works offline for seven days. This covers npm packages only.

## Tutorial: use it from your AI agent

The skills are instructions that teach your agent to run `snipe-code` and to read its
results honestly. Your agent still asks before anything with side effects, according to
its own settings.

1. Install SNIPE-CODE with one of the options above.
2. Install the skills for your agent:

   ```bash
   snipe-code skill claude --install
   ```

   Replace `claude` with `codex`, `opencode`, `hermes`, `cursor`, `github-copilot`,
   `windsurf`, `antigravity` or `gemini-cli`. Hermes also needs `HERMES_HOME`; see
   [Global AI skill](#global-ai-skill).
3. Start a new session of the agent so that it finds the skills.
4. Open your project and ask in plain words:

| You want to | Say something like | Skill used |
| --- | --- | --- |
| Understand a project | "Use snipe-code to explain this project" | `snipe-code` |
| Check security | "Use snipe-code-audit to scan this project and show the high findings" | `snipe-code-audit` |
| Follow up findings | "Use snipe-code-triage to turn the last scan into issues" | `snipe-code-triage` |
| Run tests | "Use snipe-code-verify to run the tests. Show me the commands first" | `snipe-code-verify` |
| Check dependencies or quality | "Use snipe-code-quality to list the dependencies" | `snipe-code-quality` |

In Claude Code you can also type `/snipe-code-audit` and so on. To update the skills
after upgrading, delete the `snipe-code*` skill folders and install again.

## Commands

Run `snipe-code` in an interactive terminal to open the full-screen interface. It works
offline: actions are on the left, the selected action's fields at the top right, and
results below. Findings, issues and saved scans appear as a table with a detail pane.
Press Enter on a row to copy its IDs into the matching fields.

| Group | Actions |
| --- | --- |
| Project | `new`, `analyze`, `inventory` and SBOM |
| Security | `scan`, `dashboard`, `export`, legacy `audit` |
| Quality | `verify`, `quality`, `qa plan` |
| History | list, show, export, delete with preview and typed confirmation |
| Issues | sync, list and filters, overdue check, assign, start, waivers, decision history |
| Help | install AI skills, help, FAQ, version |

Keys: Up/Down move, Enter opens or runs, Left/Right change a choice, Ctrl+U clears a
field, Tab reaches the output, Esc goes back, `q` in the action list or Ctrl+C quits.
Press `/` to search the actions. The mouse also works: click an action, a field or
**Run**, click a result row twice to reuse its IDs, and scroll with the wheel. In most
terminals, hold Shift while dragging to select text. A running command shows a spinner
and Esc cancels it, which can leave partial output.
Each run shows the equivalent command and its exit code. `new`, `verify` and legacy
`audit` switch to the normal terminal so their own prompts and approvals apply.
`advisory refresh` uses the network and stays command-line only. With no interactive
terminal, a bare `snipe-code` prints usage and exits `2` without starting an operation.

Direct commands bypass the launcher, including `new`, `analyze`, `audit`, and
`verify`. For scripts, specify `snipe-code new` rather than a bare invocation.

| Command | What it does |
| --- | --- |
| `snipe-code` | Full-screen offline interface |
| `snipe-code new` | Project-generation wizard |
| `snipe-code analyze [PATH]` | Read-only report: languages and size, structure, entry points, dependencies, limits |
| `snipe-code audit [PATH]` | Legacy heuristic audit with report export |
| `snipe-code scan [PATH] [--json] [--save]` | Read-only audit; `--save` stores versioned JSON locally |
| `snipe-code export <scan.json> --format <md,pdf,docx,sarif> --output <DIR>` | Export saved scan result to explicit directory |
| `snipe-code history` | Manage locally saved scan runs; export writes JSON |
| `snipe-code inventory [PATH]` | List recorded dependencies or print a CycloneDX SBOM |
| `snipe-code dashboard <scan.json> --output <new.html>` | Create an offline HTML report |
| `snipe-code issues` | Track findings and decisions from saved runs |
| `snipe-code skill [AGENT] [--install]` | Preview or install global AI agent instructions |
| `snipe-code verify [PATH]` | Runs the quality gates the project declares |
| `snipe-code quality [PATH] --config <FILE>` | Versioned quality gates; see quality gate configuration below |
| `snipe-code version` | The compiled version (alias `--version`) |
| `snipe-code help [command]` | General help and per-command help |
| `snipe-code faq` | Install, uninstall, troubleshooting |

### Where each command runs and what it writes

| Command | Run it from | Reads | Writes | Exit codes |
| --- | --- | --- | --- | --- |
| `new` | the directory that should hold the new project. The project is created at `<current directory>/<name>`, so `cd` to its parent first. A path argument does not move it. | the embedded templates, or `SNIPE_CODE_TEMPLATES` | `<current directory>/<name>/`; Git actions depend on the invocation, as described below | `0` generated, `1` generation failed, `2` usage error, `3` runtime error |
| `analyze [PATH]` | anywhere; `PATH` defaults to the current directory | project files | nothing | `0`, `2`, `3` |
| `audit [PATH]` | anywhere; legacy defaults to current directory | project files | legacy report files inside `PATH` | `0`, `1`, `2`, `3` |
| `scan [PATH] [--json] [--save]` | anywhere | project files, optional snapshot | summary or JSON on stdout; history DB only with `--save` | `0`, `2`, `3`; `--gate` adds `1`, `4` |
| `inventory [PATH]` | anywhere | root dependency files | stdout only | `0`, `2`, `3` |
| `dashboard` | anywhere | one or two scan JSON files | new HTML file | `0`, `2`, `3` |
| `issues` | anywhere | local history DB | local issue records and JSON on stdout | `0`, `3` |
| `quality [PATH] --config <FILE>` | anywhere | project files, policy, optional LCOV and baseline | summary or JSON on stdout; history DB only with `--save` | `0`, `1`, `2`, `3`, `4` |
| `export <scan.json> --format <formats> --output <DIR>` | anywhere | versioned scan result | selected report files inside `DIR` | `0`, `2`, `3` |
| `history` | anywhere | local history DB | JSON file for export; DB for delete | `0`, `2`, `3` |
| `skill [AGENT] [--install]` | anywhere | embedded skill instructions and home environment | nothing on preview; skill directory and file on install | `0`, `2`, `3` |
| `verify [PATH]` | the project directory, or point `PATH` at it | manifests | an explicit report when requested; gates may write into the project | `0`, `1`, `2`, `3`, `4` |
| `help`, `version`, `faq` | anywhere | nothing | nothing | `0` |

Commands with side effects:

- `new` creates a project. Interactive Git initialization and commit require separate
  choices; non-interactive `new` attempts both when Git is available.
- `scan` is read-only unless passed `--save`, which writes to the local history database.
- Legacy `audit` writes reports into the scanned directory. Without a terminal it skips
  the format prompt and exports Markdown, printing
  `Terminal non-interaktif — default export: markdown.` first.
- `verify` runs the project's commands. For example, `npm install` leaves `node_modules/`
  and `package-lock.json`, `go mod tidy` rewrites `go.mod` and adds `go.sum`, `dotnet
  restore` leaves `obj/`, and Maven leaves `target/`. Pass `--no-install` to skip the
  install gate and use the dependencies already on disk.

## new: scaffold a project

```bash
snipe-code                                    # full-screen interface
snipe-code new --dry-run                      # preview the structure, write nothing
snipe-code new --ai-tools cursor,claude-code  # pick AI artifacts without prompting
snipe-code new --ai-tools none --name demo --json
snipe-code new --template blog --frontend nextjs --backend none --database none --name site
```

The interactive wizard selects preset, frontend, backend, database, project name,
AI integrations, Git initialization, and initial commit. It shows the destination
and selections before offering Preview, Create project, Back, or Cancel. Preview
shows planned files without creating the project. An existing destination prompts
for cancellation or overwrite. Git initialization and commit are separate choices;
a declined or unavailable Git action leaves the generated project in place.

Presets add structure to the selected framework stack. No preset adds no
preset-specific files; Company Profile adds page and layout structure; Portfolio
adds portfolio structure; Blog adds MDX, a sample post, and static RSS. Docker,
CI, and AI workspace files are written during generation.

The project directory is created at `<current directory>/<name>`, so run the wizard
from the folder that should hold it. The name comes from the prompt or `--name`; no
argument redirects the output somewhere else.

| Flag | Effect |
| --- | --- |
| `--dry-run` | Print the structure without creating a file |
| `--template <id>` | `none`, `company-profile`, `portfolio`, or `blog`; skips the template prompt |
| `--frontend <id>` | `nextjs`, `react-vite`, `vue`, `nuxtjs`, or `none`; skips the frontend prompt |
| `--backend <id>` | `dotnet8`, `nestjs`, `go-gin`, `spring-boot`, `laravel`, or `none`; skips the backend prompt |
| `--database <id>` | `postgresql`, `mysql`, or `none`; skips the database prompt |
| `--ai-tools <ids\|none>` | AI agent artifacts to generate, comma separated; `none` skips the prompt and generates none |
| `--name <n>` | Skip the project-name prompt |
| `--json` | Generate result (`project`, `ai_tools`, `ai_artifacts`, `ai_artifact_types`, `ai_overlaps`, `files`, `outcome`) as JSON on stdout, progress on stderr |

With no terminal, explicit `snipe-code new` uses defaults and does not prompt: preset
none, frontend Next.js, backend none, database none, project name `my-project`. Pass
`--name` to make the project name explicit. After generation it attempts Git init and
an initial commit when Git is available; failures are warnings.

Supported stacks. Frontend: Next.js, React (Vite), Vue, Nuxt. Backend: .NET 8,
NestJS, Go (Gin), Spring Boot, Laravel 12. Database: PostgreSQL, MySQL. A generated
project carries `.env.example`, `.gitignore`, `docker-compose.yml` for backend and
database combinations, CI/CD workflows, and test infrastructure.

## analyze: what a project is made of

```bash
snipe-code analyze .                 # text report
snipe-code analyze ../other --json    # the same report as JSON on stdout
```

Read-only and offline: no file in the target project is created, modified, or deleted,
and nothing is fetched from the network. The report has five sections:

- Languages: each language found, with its file and line totals.
- Structure: top-level entries and the project parts the audit detector recognizes.
- Entry points: where execution starts for each part, for example
  `frontend/src/main.tsx`, `backend/main.go`, `src/main.rs`, `*Application.java`,
  `Program.cs`, `artisan`.
- Dependencies: what each manifest declares (`package.json`, `composer.json`,
  `go.mod`, `Cargo.toml`, `pom.xml`, `*.csproj`).
- Limits: what it could not analyze.

Traversal reuses the audit walkers, so dependency and build output directories
(`node_modules`, `vendor`, `target`, `dist`, `build`, `bin`, `obj`, `out`, `coverage`,
`reports`) and hidden directories are left out of the numbers. One exception: `src/bin`
holds real source in a Rust crate, so it still counts.

What the Limits section says:

- The figures are line counts, not lines of code. Blank lines and comments are
  included: there is no code-versus-comment split, which would need a parser per
  language.
- `pom.xml` and `*.csproj` are scanned for dependency element names rather than
  parsed, because this tool ships no XML parser. The other four manifests are parsed.
- Files whose extension is outside the language table are reported as not analyzed
  with their file count, instead of being dropped.

Exit status: `0` report printed, `2` usage error, `3` the path is missing or is not a
directory. The `--json` output carries the same findings as the text report.

## inventory: list dependencies offline

```bash
snipe-code inventory . --json
snipe-code inventory . --cyclonedx > sbom.json
```

`--json` shows coverage for each root file: `composer.lock`, `Cargo.lock`, `go.mod`
and npm `package-lock.json` v3. `--cyclonedx` prints a CycloneDX 1.5 JSON SBOM.
Both describe recorded names and versions, not what runs in production. Go entries
are declarations only. Inventory neither installs packages nor checks advisories.

## audit: security scan

```bash
snipe-code scan . --json > scan.json
snipe-code export scan.json --format md,pdf --output ./reports
snipe-code audit . --export md --json     # legacy; writes report file and JSON
```

`scan` runs heuristic checks and Rust candidate analysis. `--json` prints an
envelope with `schema_version: 2`. Only `--save` writes to local history.
Without `--gate`, exit `0` means the scan finished, even if it found issues.

```bash
snipe-code scan . --gate source
snipe-code scan . --gate dependencies --snapshot ./advisories
snipe-code scan . --gate all --snapshot ./advisories --json
```

`source` fails on HIGH source findings. `dependencies` fails on high or critical
package advisories. `all` checks both. Read `result.security_gate` in JSON or use
the exit code: `0` pass, `1` fail, `4` incomplete, `2` usage error, `3` runtime error.
A failure takes precedence over incomplete evidence. For example, without a
failure, a missing snapshot makes the dependency gate incomplete. The source
gate also returns `4` if no SAST file was evaluated or any returned `unknown` or `error`.
It also returns `4` when either heuristic rule group did not finish.

The line heuristics read PHP, Go, Java, C#, Rust, JavaScript/TypeScript (`.js`,
`.jsx`, `.mjs`, `.cjs`, `.ts`, `.tsx`, `.mts`, `.cts`) and `.vue` files. They flag
literal secrets and SQL built by concatenation, plus interpolation in PHP strings,
JavaScript/TypeScript template literals and Go `Sprintf`. Each check sees one line,
so multi-line queries and values passed through variables are missed. Object and
PHP array entries whose value contains spaces or repeats the key are treated as
labels, which also skips a real passphrase written that way. These checks are not
language analysis: PHP, Go, TypeScript and Vue stay `unknown` under SAST.

Rule version `heuristic-3` changes finding fingerprints. Comparisons with scans
saved under an earlier rule version report `unknown` instead of new or resolved.

Rust rules cover straight-line local bindings from `std::env::var`/`args` to
`sh`/`bash -c` command chains, SQL methods (`execute`, `query`, `query_row`,
`prepare`), and `axum::response::Html`/`warp::reply::html`. SQL receiver types are
not resolved. Bound parameters remain separate from SQL text; `ammonia::clean`
and `html_escape::encode_safe` protect the modeled HTML output, not shell or SQL.
Findings carry rule ID/version, confidence, candidate label and line evidence,
without source text. The paired corpus is `tests/fixtures/sast/rust`.

The adapter does not resolve aliases, types, cross-function flows or macro
expansion. Unsupported control flow/transforms and parser input budgets report
`unknown`; invalid Rust reports `error`. Other source languages remain
`unknown`, not clean. Parsing is bounded by source size, delimiter depth and an
operator budget, not a wall-clock timeout. Legacy heuristic identities stay
separate from Rust rule versions.

SCA reads the scan root's `package-lock.json` version 3, including pinned direct
and transitive npm packages. Other ecosystems, workspace/link/git dependencies,
aliases, missing lockfiles and incomplete graphs produce `unknown`. Results live
in `result.sca` with package/version, installed path, advisory ID, severity and
snapshot provenance. They do not change legacy heuristic severity totals.

```bash
snipe-code advisory refresh ./app --cache ./advisories --yes
snipe-code scan ./app --snapshot ./advisories --json --save
```

Refresh requires `curl` with HTTPS and sends package names and exact versions to
`https://api.osv.dev/v1/query`, not source or credentials. It accepts GHSA records
from GitHub Advisory Database (CC-BY-4.0); no live advisory data ships with the
binary. Snapshots contain format version, retrieval/expiry timestamps and SHA-256.
They expire after seven days. SHA-256 detects corruption, not authenticity;
refresh trusts HTTPS. Invalid updates retain the previous active snapshot.

Scan performs no refresh or network request. Without `--snapshot`, advisory
status is `unknown`. The option accepts a snapshot file or cache directory.
Missing, malformed or corrupt snapshots stay `unknown`; expired snapshots stay
`stale`, not clean. A clean package result covers only its cached version query,
not all vulnerabilities or ecosystems. Tests use synthetic responses, not live OSV.

`audit --json` keeps its legacy `AuditResult` format. `scan --json` emits versioned
envelope. `export` reads either format and writes selected `md`, `pdf`, `docx`, or `sarif` reports
into an existing directory. It never rescans source.

`snipe-code export scan.json --format sarif --output ./reports` writes
`Audit_Report.sarif` (SARIF 2.1.0). Results cover source findings only.
Check the gate exit code separately: an empty result list can mean incomplete analysis.

By default, the project ID depends on the checkout path. Pass the same
`--project-key team.service` to `scan` and `quality` across clones to share an ID.
Choose a unique key per project in trusted CI configuration. Reusing a key
combines unrelated histories. Existing path-based runs keep their original IDs.

```bash
snipe-code scan . --json --save
snipe-code history list
snipe-code history show <run-id>
snipe-code history export <run-id> --output ./scan.json
```

`history export` writes the canonical envelope as JSON. Use `export scan.json --format
md,pdf,docx --output DIR` to render reports.

History is opt-in. SQLite lives under `%LOCALAPPDATA%/snipe-code` on Windows,
`~/Library/Application Support/snipe-code` on macOS, or `$XDG_DATA_HOME/snipe-code`
(default `~/.local/share/snipe-code`) on Linux. Set `SNIPE_CODE_DATA_DIR` to select
another location. History has no automatic expiry. Finding paths are relative, descriptions are redacted,
and Unix files use owner-only permissions. SQLite is not encrypted; protect the user
account and backups accordingly. Windows uses inherited ACLs; owner-only access is
not enforced by SNIPE-CODE. Saving and reading history use no network or project
database credentials.

### Review saved scans offline

```bash
snipe-code dashboard scan.json --output report.html
snipe-code dashboard scan.json --previous previous.json --output comparison.html
```

Each command creates a standalone HTML file and refuses to overwrite an existing
file. `--previous` compares finding counts for the same project. The dashboard
reads the quality delta from the saved scan rather than recalculating it.

Use `history list` to find a saved run ID. Sync runs in chronological order,
then use the issue ID from `issues list` to assign work or review decisions.

```bash
snipe-code issues sync <run-id> --sla-days 30
snipe-code issues list --project <project-id>
snipe-code issues assign <issue-id> platform-team
snipe-code issues start <issue-id>
snipe-code issues audit <issue-id>
snipe-code issues notify --project <project-id>
```

The default deadline is 30 days from first detection. `notify` prints overdue
issues as JSON and exits `3` if any are overdue. It sends no messages.
`issues exception` and `issues false-positive` require a reason and an expiry
date within 365 days. See `snipe-code help issues` for accepted reasons.
Only comparable rescans can verify or reopen issues.
Lists prioritize HIGH, then MEDIUM, then LOW; ties use the earliest deadline.
Fingerprints include line numbers. Moving a finding can create another issue;
the previous issue remains inconclusive rather than being automatically verified.
Quality baseline comparison also returns unknown when a moved finding cannot
be distinguished from a replacement in the same file and rule.

### Delete project history

Run `snipe-code history delete <project-id> --dry-run` with the project ID from
`history list`. Check the run count before proceeding. Confirmation permanently
deletes all saved runs, issues and decision history for that project.
To proceed, run `snipe-code history delete <project-id> --confirm <preview-token>`
with the token from the preview. Preview again if the token is stale.

### Legacy audit behavior

Audit traversal skips symbolic links and Windows reparse points, including junctions,
before opening their targets. Canonical-path checks also reject reads outside the
selected root. This does not make audit a sandbox for concurrent filesystem changes.

Legacy `audit` remains compatible during migration and writes `Audit_Report.*` into
the scanned directory. It prints a side-effect notice to stderr. Legacy `--json` keeps
valid JSON on stdout while report files are still written.

Exit code:

- `0`: audit finished, no HIGH finding
- `1`: a HIGH finding was found
- `2`: usage error, for example an invalid export format
- `3`: runtime or export error, for example a missing path

The audit is heuristic. The report names the detected contexts, the rule groups that
ran, and the excluded paths. "No findings detected by evaluated rules" does not prove
a project is safe.

## Quality gate configuration

Run either example from this checkout. Replace `./app` with the project directory.

```bash
snipe-code quality ./app --config examples/quality-rust.json
snipe-code quality ./app --config examples/quality-polyglot.json --json
```

The [Rust policy](examples/quality-rust.json) checks cyclomatic and cognitive
complexity, function length, duplicate blocks, line length and trailing whitespace.
The [polyglot policy](examples/quality-polyglot.json) checks only line length and
trailing whitespace across PHP, Vue, JavaScript, TypeScript, Go, Rust, Python,
C# and Java. These text checks do not extend Rust security analysis to other languages.

`quality` exits `0` for pass or disabled, `1` for failure, `2` for usage or
configuration errors, `3` for runtime errors or no metric, and `4` for incomplete
results. Use `--save` to keep a run in local history.

### Import line coverage

`quality` imports LCOV from your test runner. The static scan does not compute coverage.
Save the policy below as `quality.json`, then
run `snipe-code quality . --config quality.json --coverage lcov.info`.
For `new-findings`, supply `--baseline <scan.json>` and `--base-ref <ref>` together.

`lcov-line-coverage` counts only `DA` lines in the report after exclusions.
Files missing from the report do not lower the percentage. Function and branch
counts do not contribute. The threshold `6000` means 60% in basis points.

Use a UTF-8 LCOV file of at most 1 MiB, 100,000 rows and 4,096 distinct source
files. Each `SF` path must point to a file inside the project without crossing
symlinks. Each source file is limited to 1 MiB. Duplicate files or lines,
out-of-range lines and inconsistent `LF` or `LH` totals invalidate the import.
Missing or invalid coverage follows the metric's `unknown` policy rather than
counting as zero.

<!-- quality-config-example -->
```json
{
  "version": 1,
  "enabled": true,
  "metrics": [
    {
      "id": "rust-function-lines",
      "version": 1,
      "unit": "lines",
      "required": true,
      "comparison": "maximum",
      "threshold": 100,
      "unknown": "unknown",
      "exclusions": ["src/generated"]
    },
    {
      "id": "rust-duplicate-blocks",
      "version": 1,
      "unit": "blocks",
      "required": true,
      "comparison": "maximum",
      "threshold": 20,
      "unknown": "fail",
      "exclusions": []
    },
    {
      "id": "lcov-line-coverage",
      "version": 1,
      "unit": "basis-points",
      "required": false,
      "comparison": "minimum",
      "threshold": 6000,
      "unknown": "unknown",
      "exclusions": []
    },
    {
      "id": "new-findings",
      "version": 1,
      "unit": "findings",
      "required": false,
      "comparison": "maximum",
      "threshold": 0,
      "unknown": "unknown",
      "exclusions": []
    }
  ]
}
```

## verify: run the project's own gates

```bash
snipe-code verify .                        # every declared gate
snipe-code verify ../project --only test    # re-run one gate
snipe-code verify . --security              # add the dependency vulnerability gate
snipe-code verify . --no-install            # skip the install gate
```

Gates come from the project's manifests, not from this tool's stack list, so
`snipe-code verify` works on any project it recognizes:

| Manifest | Gates run |
| --- | --- |
| `package.json` | `npm install`, then `npm run <script>` for the declared `typecheck`, `lint`, `test`, `build` |
| `composer.json` + `artisan` | `composer install --no-interaction --no-progress`, `php artisan test` |
| `composer.json` + `phpunit.xml` | `composer install --no-interaction --no-progress`, `php vendor/bin/phpunit` |
| `go.mod` | `go mod download`, `go mod tidy`, `go vet ./...`, `go test ./...`, `go build ./...` |
| `pom.xml` | `mvn test`, `mvn package -DskipTests` |
| `*.csproj` / `*.sln` | `dotnet restore`, `dotnet test --no-restore`, `dotnet build --no-restore` |

Gate order is fixed: `install`, `lint`, `typecheck`, `test`, `build`, plus `security`
when requested. Each gate reports `passed`, `failed`, `unavailable`, `blocked`, or
`not-applicable`. A missing tool or blocked action does not count as a pass. A run
with mixed passed and unavailable/blocked gates has aggregate status `incomplete`.

Before each applicable gate, `verify` previews commands, working directories, and
known effects, then asks for approval tied to that gate scope. Without a terminal or
approval, the gate is `blocked`. For install and test gates, detected remote,
production-like, and ambiguous database targets are blocked before execution. If no
target is detected, `verify` says the target is unknown and requires approval; that does
not prove the project avoids a database. Preflight omits database credentials from its
target summary. `--only` limits preview and approval to the selected gate.

Preflight checks recognized DB environment variables and `.env`, `.env.local`,
`.env.test`, `.env.test.local`, `.env.testing`, and `.env.testing.local` in each
gate's directory. It does not inspect every framework configuration or hardcoded target.
Inherited environment values take precedence for the same key; conflicting unoverridden
dotenv values are blocked.
Child output is filtered for recognized DB usernames and passwords from the process
environment and six `.env` variants in the gate directory, including URL userinfo,
percent-decoded forms, uniformly upper- or lowercase percent escapes, and JSON string
escaping. Mixed-case escapes, unknown credential sources,
other encodings, child-created or transformed secrets are not guaranteed to be masked.
Do not place secrets in command arguments or paths; review output before sharing.

Localhost and a test-like database name do not prove isolation from shared data.

Install may download dependencies, write files, and run install hooks. Tests may write
files, access databases, or use the network. Lint, typecheck, and build commands may
write files or use the network; security commands may query vulnerability data. Child
command output can contain secrets, even when the preflight target summary omits them.

`verify-generated` creates and checks a project in its own temporary workspace. It
removes recognized inherited database target variables before starting gate commands.
The workspace is not a sandbox: commands can still access network, hardcoded targets,
and host files. The harness does not accept a caller-supplied project path.

Paths within a template override must be relative. Generation checks for traversal,
symlinks, and Windows reparse points before staging, but concurrent changes to the
override tree can race with these checks.

Exit code:

- `0`: every applicable gate passed
- `1`: a gate failed
- `2`: usage error, for example `--only` naming a gate that does not apply
- `3`: no gate executed or no project gate was found (`tidak ada gate yang dijalankan`)
- `4`: partial result; an applicable gate was unavailable or blocked after another
  gate executed

Use `--json` for a machine-readable report containing per-gate and aggregate status.

To save verification results, choose one format and an explicit destination:

```bash
snipe-code verify . --report json --output verify.json
snipe-code verify . --report junit --output verify.xml
snipe-code verify . --report md --output verify.md
```

These are test and quality-gate reports, not audit security reports. Existing files
are kept unless `--overwrite` is supplied. A successful write keeps the gate's
exit code; a write error exits `3`. File reports and stdout `--json` are separate
options. Project commands still need approval and can write files or use the network.
In CI without approval, applicable gates are blocked rather than marked as passed.

Preflight does not sandbox project commands or prove all their side effects. Approved
commands run with host permissions and may access network or files beyond the project.
They can write `node_modules/` and `package-lock.json` (`npm install`), update `go.sum`
and `go.mod` (`go mod tidy`), and create `target/`, `obj/`, or `bin/`. Nothing is
removed. `--no-install` skips install and reports `not-applicable`; combining it with
`--only install` is a usage error. Use `snipe-code analyze` or `snipe-code scan` for
read-only checks. Legacy `audit` writes reports into the scanned directory.

`--security` uses the scanners each ecosystem ships: `npm audit`, `composer audit`,
`dotnet list package --vulnerable`. Go and Java report this gate as `not-applicable`
with a reason, since `govulncheck` and OWASP dependency-check are not part of their
default toolchains.

A project with more than one part, such as `frontend/` and `backend/`, is verified
part by part in its own directory. An unrecognized project reports `no gates found`.
Known limitation: detection uses `audit::detect_scopes`, which does not recognize
Python or Ruby yet.

## Templates

Each stack and preset body is a real file under `templates/`, embedded into the binary
at build time, so scaffolding does not need to download templates:

```text
templates/
├── frontends/<id>/          # nextjs, react-vite, vue, nuxtjs
│   ├── manifest.txt         # name=..., init=..., install=...
│   ├── folders.txt          # one folder path per line
│   └── files/<path>         # content generated at that same path
├── backends/<id>/           # dotnet8, nestjs, go-gin, spring-boot, laravel
│   └── (manifest.txt, folders.txt, files/<path>)
└── presets/<id>/            # preset.json and content/<template_source>.txt
```

Adding or changing a template needs no Rust edit: change files under `templates/` and
run `cargo build`.

To override locally without recompiling, point `SNIPE_CODE_TEMPLATES` at a directory
laid out like `templates/`:

```bash
SNIPE_CODE_TEMPLATES=/path/to/working-templates snipe-code new
```

Resolution is per file. A file the override directory provides wins over the built-in
default, and files it does not provide keep the default, so a partial override is
valid. Example: only `frontends/nextjs/files/package.json` to bump a dependency
version. The `new` output names the source it used, `Templates: local templates from
<dir>` or `Templates: built-in templates`.

## Global AI skill

The global skill is separate from project-local `new --ai-tools` artifacts. It installs
instructions for a host AI agent; `snipe-code` itself is a deterministic CLI, not a
model or test author. Installation neither starts an agent nor guarantees discovery;
use the agent's skill discovery or invocation mechanism and ask it to use the
`snipe-code` skill. Check the agent's documentation for its exact invocation syntax.
The skill asks the agent to check CLI help for the installed version.

After the agent discovers the skill, invocation depends on the host:

- Claude Code: start a prompt with `/snipe-code` ([skills documentation](https://code.claude.com/docs/en/skills)).
- Codex CLI or IDE extension: mention `$snipe-code`, or select it with `/skills`
  ([skills documentation](https://developers.openai.com/codex/skills)).
- OpenCode: ask the agent to load the `snipe-code` skill through its skill tool
  ([skills documentation](https://opencode.ai/docs/skills/)).
- Hermes: ask the agent to load the `snipe-code` skill in the selected profile;
  discovery depends on that profile's configuration.
- Cursor, GitHub Copilot, Windsurf, Antigravity, and Gemini CLI: ask the agent to
  use the `snipe-code` skill; consult its documentation for discovery and invocation.

These are agent prompts, not `snipe-code` shell commands. Names can conflict with
other skills; verify the selected skill and its location before use.

In an interactive terminal, run `snipe-code` and select **Install AI skills**,
or run `snipe-code skill`. Choose an agent, review the displayed destination, then
confirm installation; confirmation defaults to no. Without a terminal, `skill` with
no agent prints usage and exits `2`. Direct commands work without prompts:

```bash
snipe-code skill claude             # preview destination only; no writes
snipe-code skill claude --install   # install after reviewing destination
snipe-code help skill
```

Replace `claude` with the agent ID below. Paths show the installed `SKILL.md`;
`<home>` is `USERPROFILE` on Windows or `HOME` elsewhere. The relevant home must be
nonempty and absolute, including for preview.

| Agent ID | Destination |
| --- | --- |
| `claude` | `<home>/.claude/skills/snipe-code/SKILL.md` |
| `opencode` | `<home>/.config/opencode/skills/snipe-code/SKILL.md` |
| `codex` | `<home>/.agents/skills/snipe-code/SKILL.md` |
| `hermes` | `<HERMES_HOME>/skills/snipe-code/SKILL.md` |
| `cursor` | `<home>/.cursor/skills/snipe-code/SKILL.md` |
| `github-copilot` | `<home>/.copilot/skills/snipe-code/SKILL.md` |
| `windsurf` | `<home>/.codeium/windsurf/skills/snipe-code/SKILL.md` |
| `antigravity` | `<home>/.gemini/config/skills/snipe-code/SKILL.md` |
| `gemini-cli` | `<home>/.gemini/skills/snipe-code/SKILL.md` |

For Hermes, set `HERMES_HOME` to the absolute home directory of the intended profile
before preview or install; it does not fall back to `HOME` or `USERPROFILE`. For
example, in PowerShell:

```powershell
$env:HERMES_HOME = 'C:/path/to/hermes/profile'
snipe-code skill hermes
snipe-code skill hermes --install
```

Install writes five focused skills, so an agent loads only the one the task needs:

| Skill | Use for |
| --- | --- |
| `snipe-code` | Scaffold, analyze, pick another skill |
| `snipe-code-audit` | Security check, gate, reports |
| `snipe-code-triage` | Saved findings, issues, dashboard |
| `snipe-code-verify` | Run or write tests |
| `snipe-code-quality` | Dependencies, metrics, QA plan |

The table below shows the `snipe-code` path; the others sit beside it under their own
names. Preview reports each skill as not installed, matching this version, or different.
After upgrading, remove the old `snipe-code` directory and install again.

Install creates parent directories and each missing `SKILL.md`. An existing skill
directory is kept, even if empty; it is never overwritten. If nothing new could be
installed, the command exits `3`. A
failed write can leave a partial file or parent directories: inspect them before retrying.
Invalid arguments exit `2`; home resolution, selection, or installation errors exit `3`.

The skill guides the agent through scaffolding, source tracing, security review,
verification, and test automation. With requested and approved test edits, the AI
agent may author tests using the project's existing framework; `verify` only runs
existing project commands and does not write tests. Test execution requires separate
approval and review of commands, database targets, isolation, and network effects.
`analyze` and default `scan` are read-only; `scan --save` writes history, `new` writes
a project, and `audit` writes reports that may replace existing reports. `verify`
executes project-controlled commands that may change files or access networks or
databases; `--no-install` does not make other gates safe. Instructions are not a
permission boundary, and outcomes depend on the host agent.

## AI agent tools

In interactive `snipe-code new`, at `[6/8] AI integrations`, use Space to select
zero or more tools and Enter to continue. Choose Continue, Back, or Cancel on the
next prompt. Alternatively, use `--ai-tools` with comma-separated registry IDs, or
`--ai-tools none` to select none. Without a terminal or `--ai-tools`, no integrations
are selected.

Selected integrations add files inside the generated project, not to global agent
configuration. Each tool receives different artifact types and paths as listed below;
selecting one does not install the tool. They do not start a model, authenticate a
provider, store credentials, or require an API key. Agent behavior and discovery
depend on the agent; generated instructions are not a runtime permission boundary.
In particular, generating Hermes skill files does not guarantee Hermes will discover or
load them automatically; check the Hermes configuration and discovery rules for your
installation.

| Tool | Rules | Skills | Commands | Workflows |
| --- | --- | --- | --- | --- |
| Cross-tool (AGENTS.md) | `AGENTS.md` | - | - | - |
| Claude Code | `CLAUDE.md` | `.claude/skills/snipe-code/SKILL.md`, `.claude/skills/snipe-qa-planning/SKILL.md` | `.claude/commands/snipe-{audit,verify,test,triage}.md` | - |
| Cursor | `.cursor/rules/snipe-code.mdc`, `.cursorrules` | - | - | - |
| OpenCode | - | `.opencode/skills/snipe-code/SKILL.md`, `.opencode/skills/snipe-qa-planning/SKILL.md` | `.opencode/commands/snipe-{audit,verify,test,triage}.md` | - |
| Antigravity | `GEMINI.md`, `.agents/rules/antigravity.md` | `.agents/skills/snipe-code/SKILL.md`, `.agents/skills/snipe-qa-planning/SKILL.md` | - | `.agents/workflows/snipe-{audit,verify,test,triage}.md` |
| GitHub Copilot | `.github/copilot-instructions.md` | - | - | - |
| Windsurf | `.windsurf/rules/snipe-code.md` | - | - | - |
| Hermes Agent | - | `.hermes/skills/snipe-code/SKILL.md`, `.hermes/skills/snipe-qa-planning/SKILL.md` | - | - |
| Codex | `AGENTS.md` | - | - | - |
| Gemini CLI | `GEMINI.md` | - | - | - |

The four named artifacts guide audit review, verification, test authoring, and triage
of saved findings.
They request separate approval for effects; the agent remains responsible for
following those instructions, and CLI preflight still applies. Generated projects
include example test infrastructure. `verify` runs existing declared tests, not
new tests inferred from source. An agent may author or repair tests from source
and requirements, subject to review and approval.

```bash
snipe-code new --ai-tools cursor,claude-code
snipe-code new --ai-tools none --name demo
snipe-code new --dry-run
```

`.ai-workspace/rules.md` and `.ai-workspace/rules.mdc` are always written.
Selected artifacts are project-local. Paths claimed by multiple integrations, such
as `AGENTS.md`, are written once and overlaps are reported. Registry entries and
artifact formats are in `templates/ai-tools.json`.

## Supported platforms

The target list lives in `.github/release-targets.json`. Both the release matrix and
the release validation read that file, and this table follows it.

| Platform | Target | Archive |
| --- | --- | --- |
| Linux x86_64 | `x86_64-unknown-linux-gnu` | `.tar.gz` |
| Windows x86_64 | `x86_64-pc-windows-msvc` | `.zip` |
| macOS x86_64 (Intel) | `x86_64-apple-darwin` | `.tar.gz` |
| macOS arm64 (Apple silicon) | `aarch64-apple-darwin` | `.tar.gz` |

Adding a target means editing that one file: the `package` matrix and the archive count
in the `publish` job read the same list, so there is no second edit.

### Checking a release

Every archive contains the executable, `LICENSE`, `README.md`, and `SOURCE_REVISION`,
alongside a checksum and a keyless signature bundle:

```bash
sha256sum --check snipe-code-<version>-<target>.tar.gz.sha256
cosign verify-blob --bundle snipe-code-<version>-<target>.tar.gz.bundle \
  --certificate-identity-regexp 'https://github.com/athallaarl66/Snipe-code/.github/workflows/release.yml@.*' \
  --certificate-oidc-issuer 'https://token.actions.githubusercontent.com' \
  snipe-code-<version>-<target>.tar.gz
```

Run those only against artifacts that are actually on the GitHub Releases page. The
same release run publishes the crate, so `cargo install snipe-code --locked` installs
the same version that was released.

## CI

This repository's CI (`.github/workflows/ci.yml`) runs the Rust gate plus a matrix that
exercises generated projects:

| Job | What it proves |
| --- | --- |
| `rust` | `cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test --all-targets --all-features` |
| `generated-frontend` | Next.js, React Vite, Vue, Nuxt: `npm install`, `npm run typecheck`, `npm run lint`, `npm run test`, `npm run build` |
| `generated-backend` | NestJS, Go Gin, Spring Boot, .NET 8, Laravel 12: the install, lint, test, and build commands each declares |
| `compose` | `docker compose config` for PostgreSQL, MySQL, and the NestJS + PostgreSQL combination |

The local gate:

```bash
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets --all-features
```

## Documentation

- `docs/README.md`: index of every document in this directory.
- `docs/features/`: PRD and technical design.
- `docs/production/`: scenario breakdowns per user story.
- `docs/uat/`: user acceptance cases and their evidence status.

## Author

Athalla ([@athallaarl66](https://github.com/athallaarl66))

## License

MIT, see [LICENSE](LICENSE).
