# Architecture

## Goals

The architecture places classification and destructive-operation safety in a shared Rust boundary, keeps the interface replaceable, isolates operating-system behavior, and allows read-only scanning and local history to evolve independently. Phase 00 defined the target boundaries. Phase 01 implements only the application shell, layer skeleton, persistence foundation, and read-only health path described below; the remaining product architecture is planned.

## System context

The following diagram is the planned product architecture. Phase 01 implements only the React-to-Tauri health path and the Rust application, platform, and persistence foundations; it does not implement the scanner, providers, project analyzer, safety policy, history features, or cleanup planning.

```text
React + TypeScript UI
          |
     typed Tauri IPC
          |
Rust application services
          |
+---------+----------+-----------+--------------+----------+
| scanner | provider | project   | safety/risk  | history  |
|         | registry | analyzer  | policy       |          |
+---------+----------+-----------+--------------+----------+
          |                  |
  cleanup planning      platform abstraction
  (separate from        |
   execution)           +-- macOS adapter (Rust, optional Swift helper)
                       +-- Windows adapter (future)
```

Tauri commands are a thin transport boundary. They parse and validate request shapes, call application services, and map typed results to IPC responses. They do not contain storage policy, provider discovery rules, SQL, or platform-specific logic.

## Layers and responsibilities

### User interface

The React interface renders data, gathers workspace choices, explains consequences, and collects explicit intent. UI state can narrow what is displayed but cannot authorize an action or override a core classification.

Frontend domain types mirror serialized IPC contracts. They are not independent definitions of safety policy.

The macOS interface uses a split-view application shell with a persistent primary sidebar, a view-oriented toolbar/header region, and a scrollable content pane. Shared React components express information architecture and interaction semantics. Semantic tokens and platform presentation layers express macOS visual conventions now and allow a future Windows presentation to adapt without forking product meaning or safety behavior.

Phase 01.5 changes this presentation layer only. It does not add application use cases, persistence records, commands, providers, scanning, or cleanup behavior. The detailed visual contract is defined in [design-system.md](design-system.md).

### Tauri interface

Tauri is the desktop shell and IPC transport. Commands expose narrow application use cases. Command payloads use explicit identifiers and typed fields rather than raw shell fragments.

Phase 01 exposes only a read-only health/capabilities query sufficient to verify boundaries. Later commands will be introduced with their owning phase.

### Rust application services

Application services coordinate use cases and own transaction boundaries. Planned services include scan coordination, workspace management, history queries, and cleanup planning. Cleanup execution is a distinct service with stricter authorization and is not introduced before its roadmap phase.

### Shared core

The core owns platform-neutral models and policies:

- provider and finding contracts;
- `SAFE`, `REVIEW`, and `PROTECTED` classification;
- action eligibility and policy decisions;
- project evidence and probabilistic activity labels;
- scan summaries, warnings, and errors;
- cleanup-plan validation; and
- history-facing domain records.

The core depends on traits for filesystem metadata, clocks, persistence, and platform capabilities. It must not depend on React or Tauri.

### Providers and registry

Each provider detects one tool or artifact family and reports structured observations. Providers do not execute cleanup, make arbitrary policy exceptions, or directly persist history. A registry supplies compatible providers to the scan coordinator based on platform and scan mode.

Provider failures are isolated. The coordinator returns partial results with warnings instead of treating one inaccessible path as a failed global scan.

### Project analyzer

The analyzer operates only within user-selected workspaces. It recognizes project boundaries and generated artifacts from explicit evidence. It may calculate an activity label, but activity is informational and never a deletion predicate.

### Safety and risk policy

The policy evaluates typed finding facts, protected rules, platform facts, and proposed actions. Provider classifications are claims to validate, not authority. The policy may preserve or raise risk; a lower-risk classification requires an explicit, versioned core rule and tests. `PROTECTED` is absorbing for normal cleanup: downstream code cannot lower it.

### Persistence

SQLite stores application-owned configuration and aggregated history behind a repository interface. Schema changes are versioned migrations. UI and providers do not issue SQL directly.

Persistence records paths only when locally required for workspace identity, project attribution, or finding history. It never stores file contents or source code. Retention policy and path-minimization rules are defined before history is implemented.

### Platform abstraction

The platform boundary supplies capabilities such as known developer locations, filesystem identity, permission status, notifications, and future native integrations. The macOS implementation is first. Swift is permitted only as a narrow helper behind this boundary when safer or substantially clearer than Rust/macOS bindings.

The future Windows adapter implements the same contracts. Windows path conventions or behavior must not leak into shared domain logic.

## Read-only scan data flow

1. UI requests a quick or explicitly chosen deep scan.
2. The command boundary validates the request and resolves selected workspace identifiers.
3. The coordinator asks the platform adapter for allowed roots and capabilities.
4. Compatible providers and the project analyzer inspect only their declared scope.
5. Providers emit structured findings and diagnostics.
6. Core policy validates or raises each classification and filters unsupported actions.
7. The coordinator aggregates sizes without double counting stable filesystem identities.
8. Persistence records local scan metadata and snapshots when history is enabled.
9. The command returns results and partial-failure diagnostics to the UI.

Cancellation and progress are explicit concerns for later scanner phases. A cancelled scan records no completed snapshot unless the persistence design explicitly supports a separately marked partial snapshot.

## Monitoring flow

The monitor schedules lightweight quick scans at `Off`, `Daily`, or `Weekly` cadence. It reads configuration, runs the same read-only coordinator, compares locally persisted snapshots, and emits a notification when a configured threshold is crossed. It has no dependency on cleanup execution and no API capable of invoking it.

Future incremental scanning or filesystem-event hints may reduce work, but events are hints that require reconciliation; they do not change safety policy.

## Cleanup lifecycle boundary

Future cleanup follows `Analyze -> Plan -> Explain -> Select -> Confirm -> Revalidate -> Execute -> Verify -> Record`. The plan contains immutable target identifiers, expected filesystem identity, classification, action, estimated bytes, and consequences. Execution accepts a confirmed plan rather than a free-form path.

Immediately before mutation, the executor canonicalizes and re-identifies the target, reruns protected rules, verifies that the action remains supported, and rejects stale or broadened scope. Result recording distinguishes estimated from measured reclaimed bytes and preserves per-target failures.

Planning and execution are intentionally absent from Phase 01.

## Conceptual data model

- **Workspace:** stable ID, user-selected path, display name, enabled state, created/updated timestamps.
- **Scan:** stable ID, mode, platform, start/end timestamps, status, versioned scanner metadata.
- **Finding:** scan ID, provider/category IDs, local target identity/path, measured bytes, classification, reclaimability, explanation, supported actions, diagnostics.
- **CategorySnapshot:** scan ID, category ID, total bytes, potentially reclaimable bytes.
- **WorkspaceSnapshot:** scan/workspace IDs, total bytes, project count, diagnostics.
- **Project:** stable ID, workspace ID, root identity/path, detected ecosystems.
- **ProjectSnapshot:** scan/project IDs, total and generated bytes, activity evidence and label.

Normalization and retention are finalized in the history phase. These concepts prevent scan execution, persistent identity, and time-series aggregation from collapsing into one record.

## Error model and observability

Expected outcomes are typed: inaccessible path, unsupported platform capability, changed target, cancelled scan, provider failure, and persistence failure. User messages name the affected provider or scope and say whether results are partial. Logs remain local, avoid file contents and secrets, and redact paths when full paths are not necessary.

No telemetry is enabled by default. Networking is absent unless a future approved requirement explicitly introduces it.

## Resource constraints

Quick scans use bounded concurrency and known roots, avoid following unsafe symlink escapes, and support cancellation. Periodic work is coarse-grained and never a constantly recursive disk scan. Expensive metadata, including Git history, is queried only when it materially improves a result and can be obtained cheaply.

## Phase 01 boundary

Phase 01 implements a Tauri 2 shell and React/TypeScript foundation screen, Rust core/application/platform/persistence boundaries, a SQLite connection and migration foundation, and one read-only `get_app_health` contract that crosses those layers. Tests, formatting, linting, production frontend builds, local debug application builds, and macOS CI verify this foundation.

The command registry contains only `get_app_health`. Phase 01 contains no provider, workspace behavior, filesystem scan, cleanup planning or execution, background monitor, notification, Windows implementation, privileged helper, or Full Disk Access flow. These exclusions are architectural boundaries, not merely absent UI controls.

## Phase 01.5 presentation boundary

Phase 01.5 implements the macOS application shell, semantic visual tokens, system-responsive appearances, accessible component primitives, and the redesigned foundation view. Functional verification passes; human visual QA remains pending, so the phase is not complete. The React reorganization continues to display the read-only `get_app_health` result without expanding the Tauri command registry or Rust application behavior.

The shell reserves an information architecture for Overview, Workspaces, Projects, Categories, History, and Settings without pretending that later-phase routes or data exist. Any future-area label shown during Phase 01.5 is visibly noninteractive and identified as unavailable; mock storage measurements are not presented as analysis results.

The design boundary is platform-adaptable rather than visually universal. Product concepts, accessibility semantics, and component responsibilities can remain shared, while chrome, spacing, materials, selection treatment, icon sizing, and control styling may differ behind a future Windows presentation layer. Phase 01.5 introduces no Windows implementation.

## Workspace configuration boundary

Phase 02 workspaces are optional: zero or more user-selected folders and a first-run choice between adding a workspace and skipping configuration. Future global providers may operate without a workspace. Neither the UI nor application services may infer `~/Repositories` or any other default project root.

The reviewed [Phase 02 specification](superpowers/specs/2026-10-16-phase-02-workspaces-design.md)
and [implementation plan](superpowers/plans/2026-10-16-phase-02-workspaces.md)
are implemented through Tasks 1–8: configuration-only workspace use cases, a
Rust-owned native folder picker, bounded root metadata validation, schema-2
transactional SQLite persistence, seven constrained application commands, and
Overview/Workspaces configuration UI. Consolidated functional verification
passes; human visual QA is PASS by explicit approval. Phase 02 is accepted for
development with open native verification, not for distribution, under its
[specific acceptance decision](superpowers/reviews/2026-10-16-phase-02-workspaces-verification.md#human-acceptance-decision--2026-10-16).
The [verification record](superpowers/reviews/2026-10-16-phase-02-workspaces-verification.md)
separates automated, browser, native and human evidence. Removing a workspace
removes only its application-owned configuration, never its folder. The
Phase 01/01.5 single-health-command restriction is historical phase scope.
Availability is an explicit temporary root observation, not a scan or permission
guarantee. Phase 03 adds the separately authorized manual scanner below.

## Phase 03 read-only scanner boundary

The [scanner specification](superpowers/specs/2026-10-16-phase-03-scanner-core-design.md)
and [task plan](superpowers/plans/2026-10-16-phase-03-scanner-core.md) describe
the scanner accepted for development. They add bounded metadata-only core traversal/accounting,
descriptor-relative macOS I/O, one application-owned session with frozen
configuration, four main-authorized commands and minimal existing-view controls.
Only explicit enabled workspace IDs resolve to scope; no content reads,
providers, cleanup, global scan or automatic start. Measurements are observations,
not reclaimable space; schema 2 remains unchanged and results stay in memory.

Core scanner modules own contracts, immutable measurement protection, bounded
identity accounting, diagnostics and streaming traversal. The macOS scanner
adapter owns descriptor-relative metadata and root/link identity checks.
Application activity/scans own one worker, configuration reservations, retained
request replay and bounded snapshots; no SQLite lock spans traversal. Tauri's
four narrow scan commands and native_runtime factory connect these layers.
React's App-owned controller recovers/polls visible live state and presents
explicit intent, observed metrics and coverage in the existing two views.

The isolated test executable proved inherited and new-command ACL rejection
before production runner wiring. It reuses production registration and
capabilities, never ships in app/DMG, and adds no product test mode or grants.
Native geometry/zoom/ACL evidence resolves the three tracked P02 obligations.
The [Phase 03 acceptance](superpowers/reviews/2026-10-16-phase-03-scanner-core-verification.md#human-acceptance-decision)
defers new VoiceOver checks to Phase 05 and leaves distribution unapproved.
The provider/history data flow above describes later product architecture, not
extra Phase 03 functionality. No release or Phase 04 work is included.

## Phase 04.1 provider boundary

The [JavaScript providers design](superpowers/specs/2026-11-30-phase-04-1-javascript-providers-design.md)
defines a closed npm/Yarn/pnpm registry and explicit tools-only scan. macOS
probes approved default cache layouts by bounded descriptor-relative metadata.
The existing scanner measures verified roots and the existing coordinator owns
both scan intents, cancellation, accounting and resource limits. Rust core
validates each provider finding and keeps it protected and observation-only.
The IPC start accepts only request identity, epoch and mode. Query
and cancel remain shared. Provider discovery and results stay in memory.

## Phase 04.2 scoped provider boundary

The [Node Runtimes design](superpowers/specs/2026-12-01-phase-04-2-node-runtimes-design.md)
defines the additive provider-group start alongside the legacy cache command.
The coordinator owns one worker and one retained snapshot. Fixed macOS
recipes produce bounded version-root proofs. The shared scanner and
accounting table measure verified roots, and core policy keeps runtime
findings protected. The real start route was connected after the native ACL
gate. The [verification record](superpowers/reviews/2026-12-01-phase-04-2-node-runtimes-verification.md)
tracks the remaining keyboard and human visual checks.

## UI verification boundary

Every phase that changes user-facing UI has two independent acceptance gates: functional QA and human visual QA. Automated checks and agent inspection can produce `FUNCTIONAL QA: PASS`; only human inspection of the running application can produce `VISUAL QA: PASS`. A UI phase remains incomplete while its visual result is awaiting human review.
