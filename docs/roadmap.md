# Roadmap

The roadmap is ordered by risk. Each phase must meet its verification and safety gates before later work relies on it.

## Phase 00 — Product Foundation

Define the product, architecture, safety model, provider contract, contribution rules, security posture, roadmap, and Phase 01 implementation plan. Deliver documentation only.

## Phase 01 — Application Foundation

**Complete.** The Tauri 2, React, TypeScript, Vite, and Rust application shell, core/application/platform/persistence boundaries, SQLite migration and repository foundation, read-only health contract, tests, linting, formatting, local debug build, and macOS GitHub Actions CI are in place. This phase implements no scanning, providers, workspace behavior, cleanup, monitor, notifications, Windows support, privileged helpers, or Full Disk Access flow.

## Phase 01.5 — macOS Design Foundation

**Implemented; human visual QA pending.** The macOS-first visual foundation provides a sidebar-based application shell, compact desktop hierarchy, semantic design tokens, system-driven light and dark appearances, reusable UI primitives, accessible interaction states, and a redesigned foundation screen. Functional verification passes, but the phase is not complete until human visual acceptance. This phase changes presentation only. It retains the existing read-only health query and does not add workspaces, scanning, providers, cleanup, monitoring, networking, telemetry, privileged helpers, Full Disk Access behavior, Windows behavior, or Swift styling helpers.

Phase 01.5 requires both `FUNCTIONAL QA: PASS` and a human `VISUAL QA: PASS`. Automated verification alone cannot complete the phase.

## Phase 02 — Workspace System

**Accepted for development; original native deferrals tracked below.** FUNCTIONAL QA: PASS
from documented historical product evidence. HUMAN VISUAL QA: PASS by explicit
human approval on 2026-10-16. RELEASE ACCEPTANCE: NOT GRANTED. See the
[specification](superpowers/specs/2026-10-16-phase-02-workspaces-design.md) and
[task plan](superpowers/plans/2026-10-16-phase-02-workspaces.md). Optional setup,
native folder selection, root validation/identity, schema-2 persistence,
constrained commands and configuration UI are implemented. Consolidated
functional gates passed; native coverage remains partial. See the separate
[verification record](superpowers/reviews/2026-10-16-phase-02-workspaces-verification.md).
The [Phase 02-only acceptance decision](superpowers/reviews/2026-10-16-phase-02-workspaces-verification.md#human-acceptance-decision--2026-10-16)
allows a PR/development integration subject to approved CI and human merge,
without claiming full native verification or distribution readiness. It is not
a general exception to phase gates. It configures future analysis roots only
and does not perform analysis or delete user files.

- [P02-NATIVE-LAYOUT](superpowers/reviews/2026-10-16-phase-02-workspaces-verification.md#p02-native-layout)
  and [P02-NATIVE-ZOOM](superpowers/reviews/2026-10-16-phase-02-workspaces-verification.md#p02-native-zoom)
  were deferred at acceptance and are now resolved by new Phase 03 native
  geometry and inherited human/native zoom evidence, without relabelling older runs.
- [P02-NATIVE-ACL](superpowers/reviews/2026-10-16-phase-02-workspaces-verification.md#p02-native-acl)
  is resolved by real WK rejection before Phase 03 scanner integration, with
  production permissions intact. New commands also passed their native gate.

Implement optional user-selected workspace configuration for zero, one, or many paths, including validation, local persistence, and macOS selection UX. First-run configuration offers both **Add workspace** and **Skip for now**. Global providers may operate without a configured workspace. A workspace grants read-only analysis scope, not deletion authority, and the application never assumes `~/Repositories` or another default project root.

## Phase 03 — Read-only Scanner Core

**Accepted for development on 2026-11-30.** FUNCTIONAL QA: PASS from recorded
evidence. HUMAN VISUAL QA: PASS by explicit human approval.
RELEASE ACCEPTANCE: NOT GRANTED. See the
[scanner specification](superpowers/specs/2026-10-16-phase-03-scanner-core-design.md)
and [human acceptance decision](superpowers/reviews/2026-10-16-phase-03-scanner-core-verification.md#human-acceptance-decision).
The implementation measures explicit enabled roots using bounded metadata-only
traversal, memory-only sessions and minimal existing-view controls, without
providers or history. Its isolated native verification checkpoint resolved
[P02-NATIVE-ACL](superpowers/reviews/2026-10-16-phase-02-workspaces-verification.md#p02-native-acl)
before real scanner integration and proved native denial for all four new
commands. P02-NATIVE-LAYOUT and P02-NATIVE-ZOOM are also resolved, as recorded
with the inherited ACL in the
[verification record](superpowers/reviews/2026-10-16-phase-03-scanner-core-verification.md#inherited-native-obligations).
[P03-VOICEOVER](superpowers/reviews/2026-10-16-phase-03-scanner-core-verification.md#p03-voiceover)
is DEFERRED WITH HUMAN APPROVAL until Phase 05 acceptance.

Implement bounded quick-scan coordination, explicit deep-scan requests, cancellation, progress, size accounting, diagnostics, and synthetic-filesystem tests. Establish protected policy enforcement before scanning real provider locations.

## Phase 04 — Developer Storage Providers

**04.1 accepted for development on 2026-12-01.** Functional and native QA pass
within the recorded scope. Human visual QA passes by explicit approval.
Release acceptance remains ungranted. See the
[JavaScript caches specification](superpowers/specs/2026-11-30-phase-04-1-javascript-providers-design.md),
[implementation plan](superpowers/plans/2026-11-30-phase-04-1-javascript-providers.md)
and [human acceptance decision](superpowers/reviews/2026-12-01-phase-04-1-javascript-providers-verification.md#human-acceptance-decision).
Phase 04.2 implements explicit JavaScript Caches and Node Runtimes groups.
See the
[Node Runtimes and scoped scans specification](superpowers/specs/2026-12-01-phase-04-2-node-runtimes-design.md)
and [implementation plan](superpowers/plans/2026-12-01-phase-04-2-node-runtimes.md).
Trusted native keyboard verification and human visual QA remain pending in the
[verification record](superpowers/reviews/2026-12-01-phase-04-2-node-runtimes-verification.md).
Phase 04.3 has yet to start.

In Phase 04.2, evaluate explicit tool-group scope and bounded budgets under
[P04-SCAN-SCALABILITY](superpowers/reviews/2026-12-01-phase-04-1-javascript-providers-verification.md#p04-scan-scalability).
Review evidence before changing any limits.

Proposed macOS sequence, subject to validation of each group's artifact and
safety boundaries:

| Subphase                                       | Candidate scope                                  |
| ---------------------------------------------- | ------------------------------------------------ |
| 04.1 — Provider Foundation & JavaScript Caches | npm, Yarn Classic/modern and pnpm caches/stores. |
| 04.2 — Node Runtimes & Scoped Provider Scans   | NVM, fnm, Volta and explicit tool-group starts.  |
| 04.3 — Apple Development                       | Xcode, DerivedData, simulators and CocoaPods.    |
| 04.4 — Android Development                     | Gradle, Android SDK and emulators.               |
| 04.5 — Testing Toolchains                      | Cypress and Playwright.                          |
| 04.6 — Additional Providers                    | Homebrew, Docker and other reviewed candidates.  |

## Phase 05 — Dashboard

Resolve [P03-VOICEOVER](superpowers/reviews/2026-10-16-phase-03-scanner-core-verification.md#p03-voiceover)
with fresh native verification before accepting this phase.

Address [P05-DASHBOARD-PRESENTATION](superpowers/reviews/2026-12-01-phase-04-1-javascript-providers-verification.md#p05-dashboard-presentation)
with clearer result hierarchy, per-tool breakdowns, iconography and expandable
technical details.

Present category, workspace, project, size, classification, explanation, warnings, and reclaimable estimates. Clearly distinguish measured size from estimates and partial scans from complete scans.

## Phase 06 — Explicit Safe Cleanup

After the read-only scanner, safety model, and dashboard are stable and tested, implement the staged cleanup lifecycle for narrowly approved `SAFE` targets: plan, explain, select, confirm, revalidate, execute, verify, and record. No automatic or scheduled cleanup.

## Phase 07 — Project Intelligence

Detect project ecosystems and generated artifacts inside configured workspaces. Add evidence-based `Active`, `Recently used`, and `Likely inactive` labels without using inferred activity as deletion authority.

## Phase 08 — Local Storage History

Persist versioned local snapshots and show today, seven-day, and thirty-day change. Define retention and path minimization before storing longitudinal data.

## Phase 09 — Background Monitor / Notifications

Before implementing the monitor, bound `retiredEpochs` while preserving
stale-response rejection. See the
[Phase 03 technical debt follow-ups](superpowers/reviews/2026-10-16-phase-03-scanner-core-verification.md#technical-debt-follow-ups).

Add lightweight `Off`, `Daily`, and `Weekly` quick-scan scheduling plus configurable local thresholds. The monitor can scan, compare, record, estimate, and notify, but has no cleanup capability.

## Phase 10 — Signed & Notarized macOS Release

Harden packaging, permissions messaging, privacy disclosures, update strategy, code signing, notarization, and release verification for the first supported macOS distribution.

## Phase 11 — Windows Platform Support

Implement a Windows adapter and Windows-specific providers while reusing the Rust core, React/TypeScript UI, persistence model, provider contracts, and safety policy.

## Ordering gates

- No destructive implementation precedes stable, tested read-only scanning, core safety policy, and dashboard explanations.
- No background monitor is introduced before manual scanning and local history are dependable.
- No platform-specific behavior is placed in shared core or UI code when an adapter can contain it.
- No phase adds automatic deletion, scheduled cleanup, default telemetry, or an assumed workspace path.
- Every phase that modifies user-facing UI requires functional QA and human visual QA before completion.
