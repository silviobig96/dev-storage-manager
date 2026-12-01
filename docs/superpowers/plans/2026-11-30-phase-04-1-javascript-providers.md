# Phase 04.1 — JavaScript Providers Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task after human review. Steps use checkbox (`- [ ]`) syntax. Use the normal checkout on the authorized feature branch.

**Goal:** Measure recognized global npm, Yarn and pnpm storage on macOS through an explicit scan, including with zero workspaces.

**Architecture:** Add a closed discovery catalog and core-validated reports. Feed verified roots into the existing traversal and accounting under one coordinator. Add one guarded start to the existing session transport and present results in Overview.

**Tech Stack:** Existing Rust workspace, macOS descriptor APIs, Tauri 2, React/TypeScript, Vite, Vitest and the opt-in native target.

**Spec:** [Phase 04.1 design](../specs/2026-11-30-phase-04-1-javascript-providers-design.md).
**Status:** Accepted for development on 2026-12-01. Release acceptance remains ungranted.
**Base:** `4c336c0e93551db820320b159b9e3b7b21474d94`.

## Global constraints

- Five fixed variants in spec order, resolved from OS account home. No user
  paths, workspaces, arbitrary environment overrides, config or package file
  reads, commands, network, telemetry, writes, sudo or FDA.
- One session, one worker, no queue. Quick 25,000 attempts/depth 8/5 s/25,000
  identities/4 MiB. Deep 250,000 attempts/depth 32/120 s/250,000 identities/32 MiB.
  36 live descriptors, 128 diagnostic groups, 32 KiB escaped root descriptors,
  128 KiB snapshot with terminal reserve, 250 ms visible polling.
- Discovery and revalidation each allow 192 issued native metadata/descriptor
  acquisitions. Initial sampling allows 32 cursor attempts per Yarn variant.
  Revalidation uses the retained marker without sampling again. Cursor attempts
  debit the shared traversal budget. Probe descriptors ≤3, separate from the
  active traversal stack except bounded anchoring. Shared cooperative deadline.
- Core validates every 04.1 finding as `Protected`, policy
  `javascript-cache-observation-v1`, no actions, `Unknown` reclaimability.
  Existing workspace DTOs and guarantees stay intact; schema 2 remains.
- Local-main and actual-parent guard. Native ACL before real provider wiring.
  No Phase 04.2–04.6, Dashboard, cleanup, history, monitor, distribution or
  Windows. Preserve P03-VOICEOVER for the Phase 05 acceptance gate.
- No dependency upgrades or tooling installs. Test provider roots only under
  synthetic adapter or controlled temporary homes. No real scans of personal paths.

## Review focus

- A plausible symlink, case alias, wrong resource type or replacement must never
  cause a fallback traversal. Root identity and marker revalidation belong to Task 3.
- Recognized defaults with empty storage differ from missing defaults or
  incomplete evidence. Outcome/coverage mapping belongs to Tasks 1, 3 and 6.
- Probe budget and DFS budget must not both spend a full entry allowance.
  Prove a cutoff with an exact count in Tasks 2 and 6.
- A tools request with the same ID as a workspace request conflicts. Pending
  starts, replay, cancellation and stale responses cross layers in Tasks 4 and 7.
- An untrusted caller with an apparently valid request must never reach an
  adapter. Typed mock and actual native denials belong to Task 5.

## File map and checkpoints

- Core catalog/policy in `crates/core/src/providers/{mod,catalog,model,policy}.rs`.
  Keep one scanner under `crates/core/src/scanner/`. Its existing model,
  accounting, diagnostics and engine gain only the root/progress adaptation.
- macOS fixed discovery and proof in `crates/platform/src/macos/providers.rs`;
  descriptor helpers and measurement anchor remain in `macos/scanner.rs`.
- Application orchestration in `crates/application/src/scans.rs` and a focused
  `provider_scans.rs`. Existing activity gate owns scope exclusivity.
- IPC in existing `src-tauri/src/{scans,registration,native_runtime}.rs`, build
  manifest and capability. Test extensions only in existing native target.
- Frontend in existing shared scan controller and a compact
  `src/features/scans/DeveloperToolsSection.tsx` rendered in Overview.

Checkpoints: **A** (Tasks 1–3) isolated core/adapter. **B** (Tasks 4–5) shared
session with counted fixture runner and native ACL. **C** (Tasks 6–7) production
wiring and minimal UI after B. **D** (Task 8) acceptance and evidence.

## Task 1: Define the closed catalog and validated report

**Files:** Create `crates/core/src/providers/{mod,catalog,model,policy,tests}.rs`;
export the module from `crates/core/src/lib.rs`.

**Interfaces:** `catalog() -> &'static [ProviderSpec; 5]`; `ProviderSpec`
binds `ProviderRootId`, `ProviderId`, `ArtifactKind`, fixed component recipe,
typed marker and supported platform/modes. `ProviderResult` includes those IDs,
category, leaf location label, `ProviderOutcome`, bounded evidence codes,
`Option<ScanMetrics>`, coverage, proposed and validated protection,
explanation code, and `coveredByRootIds`. `validate_provider_observation(&ProviderObservation) -> ProviderResult`
is the sole mapping into the serializable report.

- [x] Write `provider_catalog_is_fixed_and_mode_compatible`: assert exact IDs,
      order and recipes, stable namespace, macOS/Quick/Deep only.
- [x] Write `provider_protection_is_absorbing`: recognized proposal Review maps
      to Protected, ambiguous maps Protected, an injected Safe claim never
      lowers protection. Assert no actions, Unknown reclaimability, policy version,
      unavailable metrics null and observed empty metrics decimal zero.
- [x] Run `cargo test -p dev-storage-core provider_ --locked` and observe RED.
- [x] Implement catalog and sealed validation. Only known root labels, fixed
      message/evidence enums and validated data serialize.
- [x] Run the focused command GREEN. Commit `feat: define JavaScript provider observations and policy`.

## Task 2: Adapt the existing engine for typed root ownership

**Files:** Modify `crates/core/src/scanner/{model,engine,accounting,diagnostics,tests}.rs`,
`crates/platform/src/{scanner,macos/scanner}.rs` and current trait test doubles.

**Interfaces:** `ScanRootKey::{Workspace(WorkspaceId), Provider(ProviderRootId)}`,
`ScanRoot::{Workspace(StoredWorkspace), Provider(ProviderRootProof)}`. Define
the Rust-only proof container and discovery counters here so test roots can
exercise the engine before native probing. Change the native anchor trait to
take `&ScanRoot` plus a shared optional revalidation budget and keep
`ScanDirectory` unchanged.
Keep `scan(Vec<StoredWorkspace>, …)` as the workspace entry; add internal
`scan_roots(Vec<ScanRoot>, mode, fs, control, discovery_attempts, publish)`
through the same engine. Internal `RootSlot(u8)` indexes at most 32 registered
roots and replaces accounting's workspace ID ownership. Mapping back to typed
keys occurs outside accounting. Use typed grouped diagnostic root attribution.

- [x] Write `scan_provider_alias_and_hardlink_accounting`: same directory
      identity once, nested partial propagation and cross-provider 12-byte hard
      link gives 12 unique bytes, not 24. Reverse input order and expect fixed
      catalog ownership and zero _observed contribution_ on the covered row.
- [x] Write `scan_provider_budget_carries_discovery_attempts`: with total
      allowance 3 and discovery spent 2, issue only one traversal cursor call
      before the typed cutoff. Root-slot changes keep 64-byte identity slots,
      workspace order and workspace transport shape.
- [x] Write `scan_provider_yarn_root_exclusions`: a matching cache witness and
      unrelated repository sibling must count only admitted first-level entries.
      Pin grouped exclusion counts and no open of the sibling.
- [x] Run `cargo test -p dev-storage-core scan_ --locked` RED.
- [x] Use one DFS, one accounting table and one diagnostic accumulator. Preserve
      workspace wrapper validation. Keep provider anchor inert until Task 3.
- [x] Run the focused command GREEN, then
      `cargo check --workspace --all-targets --locked` for trait callers.
      Commit `refactor: share bounded scanner ownership across root kinds`.

## Task 3: Implement descriptor-anchored macOS discovery

**Files:** Create `crates/platform/src/macos/providers.rs` and
`crates/platform/src/macos/providers/tests.rs`; update `macos.rs`,
`macos/scanner.rs`, `crates/platform/src/lib.rs` and the core proof type.

**Interfaces:** `ProviderDiscovery::probe(root: ProviderRootId, control: &ScanControl, budget: &mut DiscoveryBudget) -> Result<ProviderProbe, StopReason>`.
`ProviderProbe` carries Missing, Unverified, Unavailable, or Verified proof,
with typed diagnostics. `ProviderRootProof` carries the variant, home/path/root
identities and one exact marker witness (relative names and identities), in Rust.
Use `StopReason` only for session-wide cancellation/time/entry cutoffs. Probe
cap exhaustion is a typed local unavailable outcome that stops further probes.
The measurement anchor revalidates it by the fixed recipe. Pass a shared
discovery budget to revalidation so it can charge actual cursor attempts before
the first measurement entry is requested.

- [x] Write native fixtures `provider_npm_probe`, `provider_yarn_classic_probe`,
      `provider_yarn_modern_probe`, `provider_pnpm_probe`. Include wrong sibling
      kinds, omitted markers, zero-length and empty cases, supported v10/v11
      and unsupported v3, archived-looking files, mixed project artifacts,
      layouts outside defaults, and fixtures with secret-shaped content that no
      code reads. Verify npm logs, Yarn root `.tmp`, pnpm index/links and
      project mirrors remain outside measurement.
- [x] Write `provider_probe_refuses_aliases_replacements_and_scope_escape`:
      symlink at each component, wrong case on a case-insensitive volume,
      symlink witness, injected mount/cloud flags, missing identity, changed
      marker/root between phases, denial. Assert zero descent into rejected roots
      and no path/raw error in serialization. Use test barriers and counters.
- [x] Write `provider_probe_budget_and_cancel`: 33rd Yarn attempt and call 193
      for discovery/revalidation never issue, sampler errors debit the budgets,
      prior proven roots can use the revalidation allowance, later unprobed
      roots report not attempted, and cancellation drops outstanding descriptors.
- [x] Run `cargo test -p dev-storage-platform provider_ --locked` RED.
- [x] Reuse native descriptor and checked attribute helpers. Resolve the OS
      account home for the real UID. Reject root and unequal real/effective
      UIDs. Use a controlled fixture home only in Rust test code.
      Implement exact component checking, home and marker replacement checks,
      and typed failures. Include local mount transition above home versus
      rejection below home and test both on injected native facts.
- [x] Verify all five valid variants in one controlled home, including a
      Yarn witness found late within the 32-attempt cap. Record issued
      discovery and revalidation calls, cursor attempts and peak live
      descriptors by variant. Confirm errors and EOF are charged and that
      sampling cannot consume the 192-call revalidation reserve.
- [x] Run focused platform tests GREEN, then
      `cargo test -p dev-storage-platform scan_ --locked`. Commit
      `feat: discover approved macOS package cache layouts by metadata`.

**Checkpoint A:** Discovery and engine are fixture-tested and have no
production provider invocation.

## Task 4: Coordinate tools scans in the existing session

**Files:** Modify `crates/application/src/{lib,scans}.rs`; create
`crates/application/src/provider_scans.rs` and
`crates/application/src/scans/tests/provider_scans.rs`; extend
`crates/core/src/scanner/model.rs`.

**Interfaces:** `DeveloperToolsScanRequest { request_id, expected_epoch, mode }`
with strict JSON shape. `ApplicationService::start_developer_tools_scan(request) -> Result<ScanSnapshot, ScanFailure>`.
Internal retained union `ScanIntent::{Workspace(ScanRequest), DeveloperTools(DeveloperToolsScanRequest)}`.
Add `ScanSnapshot.developer_tools: Option<DeveloperToolsResult>`, serialized
as `developerTools` only when present. `DeveloperToolsResult` contains exactly
five ordered `ProviderResult` rows. A counted test runner supplies fixture
results through the existing coordinator progress/finalization path.

- [x] Write `scan_provider_shared_session_and_replay`: empty DB accepts tools
      only through the explicit call, retained exact replay spends zero new
      probes, same request ID with other scope conflicts, other current start
      is busy and stale epoch rejected. Verify status/query/cancel are shared.
- [x] Write `scan_provider_cancel_retains_gate_and_bounds_json`: block a fixture
      call, cancel, assert workerActive and write gate remain held until barrier
      release, then terminal state. Assert provider progress transitions to
      Running, including with zero workspace rows. Both terminal and cancel
      envelopes retain five stable rows through payload fallback and panic.
      Top-level protection and workspace JSON stay byte-for-byte compatible.
- [x] Run `cargo test -p dev-storage-application scan_provider_ --locked` RED.
- [x] Implement scoped startup and typed snapshot publication while retaining
      the current epoch/replay order, shutdown semantics and one reservation.
      Discovery belongs to the worker outside the database and coordinator locks.
- [x] Run that command GREEN and `cargo test -p dev-storage-application scan_ --locked`.
      Commit `feat: coordinate provider scans through the shared session gate`.

## Task 5: Prove local-main authorization before real wiring

**Files:** Modify `src-tauri/{build.rs,capabilities/default.json}`,
`src-tauri/src/{registration,scans}.rs` and
`src-tauri/tests/native_acceptance/{mod,acl,scanner}.rs`; include the generated
`src-tauri/permissions/autogenerated/start_developer_tools_scan.toml` if emitted.

**Interfaces:** `start_developer_tools_scan({request:{requestId,expectedEpoch,mode}})`.
The existing query/cancel signatures remain. Shared registration exposes only
the one new guarded command. Native `provider-acl` case extends the existing
matrix and uses a counted test runner with isolated SQLite.

- [x] Write `scan_provider_ipc_contract`: authorized main receives expected
      typed response from the fixture runner, reject extra path/limit/provider/
      workspace fields, check scope replay conflict. Write ACL/actual-parent
      tests that assert no probe or worker entry on denial.
- [x] Run `cargo test -p dev-storage-manager scan_provider_ --locked` RED.
- [x] Add the guarded handler, generated command manifest and narrow local-main
      grant. Keep production provider entry unavailable.
- [x] Run the focused tests GREEN. Prepare native assets with `npm run build`.
- [x] Run in a graphical macOS session using the existing target:

```sh
CARGO_TARGET_DIR=target/native-acceptance cargo test -p dev-storage-manager --test native_acceptance --features native-acceptance,tauri/custom-protocol --locked -- --case provider-acl
```

- [x] Record actual child, other-window, external-origin and wrong-parent
      denial before runner entry, authorized counted positive, fixture DB
      unchanged by denied calls, and unchanged inherited behavior. Exit 0 plus
      assertions required. A missing bridge, timeout or locked session leaves
      the gate open. Commit `test: prove native provider scan authorization`.

**Checkpoint B:** Native receipt on the real target is required before Task 6.
If blocked, retain verified isolated work and report the dependency.

## Task 6: Connect measured provider results under the existing worker

**Files:** Modify `crates/application/src/provider_scans.rs`,
`crates/application/src/scans.rs`, `src-tauri/src/native_runtime.rs`, and add
`src-tauri/tests/native_acceptance/provider_smoke.rs` to the existing harness.

**Interfaces:** `MetadataProviderRunner` combines the typed discovery seam
and shared scanner, and implements the tools runner seam from Task 4.
Matcher maps typed root report to validated `ProviderResult`, retaining all
five variant outcomes and grouping diagnostics under the shared cap.

- [x] Write `scan_provider_integration`: recognized npm/Yarn/pnpm fixtures yield
      exact 4/5/6 logical bytes when disjoint and a shared hard link counts once.
      Denial or changed root leaves measured siblings valid; all defaults
      missing is successful empty discovery with null measurements. Nonempty
      ambiguous and skipped-by-budget states remain distinct. Denied or
      unverified-only ends Error, while all missing ends Completed with
      Unavailable coverage. Workspace scan
      may independently measure an overlap without a computed combined total.
- [x] Write `scan_provider_fixture_budget`: for Quick and Deep cover below and
      above entry/depth/identity ceilings with generated synthetic entries, exact
      scan/probe debits and fixture cancellation while blocked. Verify descriptor
      watermark, 64-byte slots, report bytes and no content/exec/write/network.
- [x] Run synthetic fixtures requiring 24,999/25,001 and 249,999/250,001
      attempts, and demonstrate the independent identity, depth and diagnostic
      cutoffs. Measure about 10,000 small native fixture files in several
      levels, with controlled hard links where supported, in both modes.
      Compare bytes against fixture construction and record attempts, observed
      time, bounded structure memory, peak descriptors, encoded result size
      and termination. Separate scanner time from IPC-to-terminal time when
      available. Use no wall-clock performance threshold in CI.
- [x] Run `cargo test -p dev-storage-application scan_provider_ --locked` RED.
- [x] Wire the real runner only after B. Pass the approved fixed discovery
      scope, clock/control, identity evidence and scan counters into the
      existing engine. Reuse finalization and publication instead of a new loop.
- [x] Run focused application tests GREEN and existing native target with
      `--case provider-smoke` using a temporary home. Record actual zero-workspace
      case, mixed valid/denied, cancel, numeric/coverage report and scope
      exclusions. Commit `feat: measure recognized developer caches with the existing engine`.

## Task 7: Present results and explicit scope in Overview

**Files:** Modify `src/lib/scans.ts`, `src/features/scans/useWorkspaceScan.ts`,
`src/App.tsx`, `src/views/{OverviewView,WorkspacesView}.tsx`, and covering tests;
add `src/features/scans/DeveloperToolsSection.tsx` and its test.

**Interfaces:** `startDeveloperToolsScan(request, invokeFn?)` wraps only the
new command. Extend controller pending intent to a tagged workspace/tools
union and add `startDeveloperTools(mode)`. One live snapshot and shared cancel.
Keep optional `developerTools` data compatible with old workspace payloads.

- [x] Write `DeveloperToolsSection.test.tsx`: zero-workspace start, unique
      accessible button names, exact size strings, coverage, Protected reason,
      variant label and warnings, unavailable vs missing vs cancelled. Assert
      absent combined totals, fake measurements and cleanup actions.
- [x] Extend controller tests for lost tools response, identical replay, cross-
      scope pending intent, stale response, current scope switching and one
      250 ms visible live poll. Extend App tests for no calls on startup/nav,
      shared live-worker gating, cancellation and returning focus.
- [x] Run corresponding focused `npm run test:run --` for changed test files
      and observe behavioral failures.
- [x] Build a compact section with existing primitives and text statuses.
      Preserve Workspaces control intent, wrapping and local path redaction.
- [x] Run focused tests GREEN, then `npm run lint` and `npm run build`.
      Commit `feat: show explicit developer tools scans and observed results`.

**Checkpoint C:** Fixture-only native smoke and frontend behavior pass.

## Task 8: Verify integration and seek human acceptance

**Files:** Add a dated 04.1 verification record under `docs/superpowers/reviews/`.
Update Task 8 and roadmap only from actual evidence. Extend the existing
`src-tauri/tests/native_acceptance/` UI case if needed for the new section.

- [x] Run `npm run format:check`, `npm run lint`, `npm run test:run`,
      `npm run build`, `cargo fmt --all --check`,
      `cargo clippy --workspace --all-targets --locked -- -D warnings`,
      `cargo test --workspace --locked`, and `git diff --check`; each exits 0.
- [x] Run the opt-in native ACL and smoke cases on the integrated artifact and a
      native provider UI case under the same harness. Use only test fixtures.
      Record both scoped starts, cancel, partial, keyboard/focus, light/dark,
      default/minimum window and 200% zoom, with native vs DOM evidence called
      out. Restore any test setting. Rerun affected inherited cases if a regression
      changes their boundary. Keep P03-VOICEOVER deferred.
- [x] Build normal `npm run tauri build -- --debug` and confirm the test
      executable, override seam, fixture markers and controlled loopback
      listener are absent from shipping targets. Verify schema, identifier,
      executable dependencies, shared registration, one worker, no content
      access, writes, subprocesses, network or secret disclosure.
- [x] Record base, tested source/artifact, fixture parameters, latency and
      limit/cancel results in the [verification record](../reviews/2026-12-01-phase-04-1-javascript-providers-verification.md).
      Functional and native QA passed on controlled fixtures.
- [x] Record the [human's explicit visual approval on 2026-12-01](../reviews/2026-12-01-phase-04-1-javascript-providers-verification.md#human-acceptance-decision).
      Voluntary real-cache observations are recorded separately from fixture QA.
- [x] Commit verified evidence and preserve the normal checkout. The current
      task authorizes publication of its feature branch.

**Checkpoint D:** Accepted for development. Functional and native QA pass within
the recorded scope, and human visual QA passes by explicit approval.
Release acceptance remains ungranted. Phase 04.2 has yet to start.
