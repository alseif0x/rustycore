# Contributing to RustyCore

This branch targets WoW Forever (`1.60.1.70170` Beta x64). Include the client build and show how
the change follows build-70170 evidence, inherited C++ gameplay references, or an applicable
shared contract.

## Start here

Read the [documentation map](docs/README.md), the [Forever runbook](docs/operations/forever-login.md),
and the [current state](docs/migration/STATE.md) before picking work. The state document is dated;
use it to understand what is evidenced and what remains open. For project-wide rules, see
[AGENTS.md](AGENTS.md).

Choose an existing issue when one matches your idea. For a new problem or bounded improvement,
open an issue before starting substantial work so the scope and ownership can be coordinated.
Create one feature branch from `forever` for the issue and keep one pull request for its agreed scope.

## Ways to help

- Improve guides, examples, links, and explanations when the maintained source is unclear.
- Report reproducible login, protocol, database, or gameplay problems.
- Add focused Rust fixes and the positive, negative, or regression tests they need.
- Compare a behavior with build-70170 captures or versioned C++ references and record the result.
- Help review an existing change, reproduce it, or discuss the tradeoffs on Discord.

## Report an issue

Include the client build, RustyCore commit, operating system/architecture when relevant,
database/data setup, exact reproduction steps, expected behavior, and observed behavior.
Attach small sanitized logs or packet evidence when they clarify the report. Do not include
passwords, connection strings, private keys, certificates, account data, or unredacted runtime
configuration; use a private channel for sensitive material.

## Work on code

For protocol, gameplay, persistence, database, or runtime work:

1. Find the complete operation and its current callers and owner.
2. Trace target build-70170 evidence (and versioned C++ gameplay references where applicable).
   Record which build the evidence covers.
3. Implement the complete agreed change, preserving the established phase/order contract.
4. Keep one canonical authority per concept; do not introduce a detached mirror just to move code.
5. Add focused tests and update the owning checkpoint or documentation when the evidence changes.

Behavior changes and structural refactors should be described separately. A parser or represented
unit does not prove that the live server path is integrated; say which level the change reaches.

## Work on documentation

Update the document that already owns the information. Keep current status dated and evidence-based,
and link to the canonical source instead of creating a second ledger or repeating a full runbook.
Check relative links and code snippets against the current repository. English is the maintained
language for project documentation.

## Local validation

Set up the [pinned sibling extractor](README.md#required-checkout-layout) (`../rustycore-extractors`)
before invoking Cargo. While developing, run focused tests against the package and target that own
your change and confirm that non-zero tests ran:

```bash
PROTOC=/path/to/protoc CARGO_BUILD_JOBS=2 cargo test --locked -p <package> --lib <test-filter>
```

Use `--bin <name>` or `--test <name>` for a binary or integration target, and drop
`CARGO_BUILD_JOBS` to `1` if available RAM is tight. Keep the same primary checkout and warm
`target/` cache across edits, and use the pinned [protoc version](.protoc-version).

On the committed candidate before publication, run `./tools/validate-full` once and add any
issue-specific checks (use `--working` for fast local iteration, `--quick` for docs-only or
QA-script-only follow-up commits after code validation is already green, or `--workspace` for
whole-workspace validation). See
[Development and validation](docs/operations/development-and-validation.md):

```bash
CARGO_BUILD_JOBS=2 ./tools/validate-full --base origin/forever
```

For build-70170 runtime probes, provision an isolated loopback fixture under `target/forever-login`
with a disposable Docker Auth DB per [docs/operations/forever-login.md](docs/operations/forever-login.md)
and never touch live services or shared realm databases. Do not claim a test, capture, build, or
live scenario that was not actually run; runtime and durability claims need the appropriate
authorized integration or fixture evidence, not library tests alone.

## Pull requests

Open or update one PR into `forever` for the issue-linked branch. External PRs retain hosted
`Full validation` and `Codex reviewer verdict`; for PRs authored by `alseif0x`, local acceptance
evidence is the required gate. A useful PR description includes:

- the user-visible or maintainer-visible problem and resulting behavior;
- the relevant build-70170 capture, C++ anchor, or reason a source comparison is not applicable;
- changed paths and focused tests/checks that were actually run;
- remaining boundaries, known parity differences, and any follow-up work.

Use `Closes #<issue>` when the PR fulfills the issue's acceptance criteria. Keep unrelated cleanup
out of the change. Reviewers should be able to trace the change, its owner, and its evidence
without reconstructing the whole migration history. Publication, merge, deployment, and live
server changes retain their separate authorization gates.

## License

RustyCore uses **GPL-3.0-or-later**, as declared in [Cargo.toml](Cargo.toml).
Read the [project notice](NOTICE) and [full license terms](LICENSE). Contributions must be
compatible with those terms. Preserve upstream authorship, license notices and provenance
when adapting code or data.

## Community

Ask in the [RustyCore Discord](https://discord.gg/mH6ACpGPb2), comment on the relevant issue, or
start a discussion on [GitHub Discussions](https://github.com/alseif0x/rustycore/discussions).
