# AGENTS.md

Instructions for coding agents working in this repository. See `README.md` for the
project overview and `plans/PLAN.md` for the plan and its decisions.

## Principles

1. **One language.** Rust end to end: no Node toolchain, no SPA build, no WASM. Views
   are maud functions, styled with the vendored Basecoat CSS; the only JavaScript is
   the vendored htmx file and `crates/web/assets/theme.js`.
2. **Low cognitive load.** Few crates, few concepts, boring dependencies. When unsure,
   pick the idiomatic Rust construct over a feature.
3. **Types carry the rules.** Check kinds and health states are enums, not strings plus
   nullable columns. Configuration is parsed into types once, at the edge.
4. **Single binary, single file of state.** `valycheck` plus one SQLite file.

## Core workflow

- Don't assume. Don't hide confusion. Surface tradeoffs.
- Minimum code that solves the problem. Nothing speculative.
- Touch only what you must. Clean up only your own mess.
- Define success criteria. Loop until verified, through `ops`, not raw cargo.
- Prefer existing project patterns over new abstractions.
- Keep root guidance short; add scoped `AGENTS.md` files near code that needs local rules.
- Put tests next to the code they cover with `#[cfg(test)] mod tests` when practical.
- Add or update tests for new behaviour.
- Rust edition is 2024. Clippy warnings are errors.

## Rust implementation guardrails

For any non-trivial Rust change, read the `code-review-rust` skill *before* editing and
follow its rules as acceptance criteria. Do not file backlog tasks during implementation;
that mode is for formal reviews only.

## Crate map

| Crate | Holds | May depend on (workspace) |
|---|---|---|
| `crates/core` | Domain types (`Monitor`, `Check`, `Assertion`, `Health`), the pure `step` state machine, rollup maths. No I/O | nothing |
| `crates/checks` | `async fn run(&Check) -> Outcome` per check kind | `core` |
| `crates/store` | sqlx on SQLite (default) or Postgres: migrations, repositories, retention and rollups | `core` |
| `crates/notify` | Alertmanager-style alerting: routes, receivers (email, webhook, alertmanager), grouping, repeat, templates | `core`, `store` (alert state and send history, TASK-0036) |
| `crates/web` | axum routes, maud views, SSE, auth, status pages, `/metrics` | `core`, `store`, `notify` (label matchers for status pages, TASK-0048) |
| `valycheck` (root) | The binary: config, wiring, scheduler supervisor, graceful shutdown | all of the above |

`core` stays pure: no tokio, no sqlx, no HTTP. The scheduler lives in the binary crate
until something needs to reuse it. A new crate, or a new edge between crates, is a
change to this table first.

## Verification

Use `ops`. It is the same gate the commit hooks and CI run, so a pass here means the
same thing everywhere.

- `ops verify`: the fast gate (fmt, clippy, build, doc, whitespace, EOF, json, yaml).
  Run it when a unit of work is done.
- `ops test`: the test suite.
- `ops qa`: the full gate (dependencies, tests, security scan). Run it once before
  declaring a task done.

While editing, run nothing: batch the edits. Do not re-run a gate after every file.

### A fresh checkout or worktree needs `mise trust`

`mise.toml` pins the toolchain and the gate tools. mise refuses to load a config it has
not been told to trust, and while it refuses every mise shim in the directory fails.
Trust is recorded per path, so each new clone and each new git worktree needs it once:

```sh
mise trust     # once per checkout or worktree
mise install   # installs the pinned versions; rerun after mise.toml changes
```

### Do not hand-roll cargo

No `cargo build`, `cargo test`, `cargo check`, `cargo clippy`, `cargo fmt`. `ops`
always builds `--all --all-features`, so there is one artifact set to keep warm, and a
partial check such as `cargo check -p one-crate` says nothing about the workspace. This
holds when a skill or checklist says to run raw cargo: **this file wins**.

The one exception: when a gate reports a *specific* failing test, a narrow
`cargo test -p <crate> <test_name>` may be used to reproduce and fix it. Return to
`ops verify` to confirm.

### Report honestly

Never write "tests pass", "verified" or "the gate is clean" for something you did not
run. Say which gate you ran and what it reported.

## Writing tests

- Never `sleep` to wait for completion: poll the condition, with a timeout as an upper
  bound.
- Never drive a forever-loop (a monitor task, the scheduler) under a bare `timeout`.
  Spawn it, poll for the condition it should produce, then cancel it.
- Put genuinely slow tests behind `#[ignore]` with a reason.

## Backlog

Work is tracked as tasks in `.backlog/`, managed with `ops backlog`:

- `ops backlog`: the overview.
- `ops backlog task view TASK-0010 --plain`: one task.

Each phase of the plan has a parent task; check a task's dependencies before starting
it. Do not change `plans/PLAN.md` decisions silently: record a new decision there.

## Commits and pull requests

- Conventional commits: `feat:`, `fix:`, `docs:`, `chore:`, `refactor:`, `test:`,
  `ci:`, with an optional scope (`feat(checks): ...`).
- No AI attribution in commits or pull requests: no `Co-Authored-By:` trailer for an
  agent and no "Generated with ..." line.
- Branch off `main`; do not commit to it directly.

## Comments

A comment earns its place by saying something the code cannot. Every comment is read, and
paid for in tokens, each time a person or an agent opens the file, so a comment that
restates the code costs more than it returns.

### Keep

- **The non-obvious why**: an invariant the types do not enforce, a security property,
  an ordering or concurrency constraint, why a value is what it is and what breaks if it
  changes.
- **A version floor together with the API that needs it**: `// needs tokio 1.38: JoinSet::spawn_blocking`.
- **A one-line summary on public items**, plus `# Errors`, `# Panics` and `# Safety` sections
  where they apply. `// SAFETY:` on every `unsafe` block.
- **Tooling headers and markers**: generated-file headers, `@generated`, template headers a
  tool writes, lint suppressions with their reason.
- **Instructions in example configs**: the comments that tell a user what to change.
- **A `TODO` that names a tracking task.** A bare `TODO` is either done now or filed.

### Cut

- **History**: "used to", "was considered and rejected", "moved from", "renamed", dated
  "reviewed state" notes. Git log and the PR hold history.
- **Arguments with a reviewer**: "checked rather than assumed", "this is intentional",
  "not a bug". Answer the reviewer in the review thread; if a reader needs the reason, state
  the reason, not the defence.
- **Restatement** of a clear name, signature or the next line: `/// Returns the user id.`
  on `fn user_id()`.
- **Duplicated cross-references**: the same rationale repeated at every call site. Say it
  once, where the constraint lives.
- **Lists that go stale**: callers, tests that cover this, cases handled elsewhere, files
  that also change. Tools find callers; lists rot.
- **User and operator prose**: how to deploy, configure or operate the system. It goes to
  the docs or the book, and a module doc links to it.

### Length

A rationale that is still needed fits in 1–3 lines. If it does not, it becomes a design
note or a decision record under the docs, and the comment is one line that links to it.

### Before writing one

Ask three questions. Would a competent reader of this code miss it? Does it say *why*
rather than *what*? Will it still be true after the next refactor of the code around it?
Write it only if all three are yes.
