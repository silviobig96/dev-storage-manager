# Phase 04.2 — Node Runtimes Implementation Plan

> **For agentic workers:** Use Superpowers `subagent-driven-development` or
> `executing-plans` in the existing checkout. Track verified steps with `- [ ]`.

- **Status** — Approved for implementation. Checkboxes reflect verified work.
- **Design** — [Phase 04.2 specification](../specs/2026-12-01-phase-04-2-node-runtimes-design.md)
- **Design base** — `700adc018c975db122b29c11d2b1e224dca9a1b9`

**Goal:** Run an explicitly selected Node Runtimes or JavaScript Caches scan
from Overview with the existing read-only engine, without requiring workspaces.

**Architecture:** A closed request enum selects an immutable group in the
current coordinator. Fixed macOS recipes produce typed runtime root proofs.
Only verified version directories reach the existing bounded walker and
accounting table. Core validates policy and application projects one bounded
snapshot. Tauri keeps local-main ACL and parent guards. React reuses the
App-owned scan controller and current Overview/Workspaces views.

## Task 1 — Group, runtime catalog and contracts

**Files:** `crates/core/src/providers/{mod,catalog,model,policy}.rs`, new
`crates/core/src/providers/runtimes.rs` and `runtimes/tests.rs`,
`crates/core/src/scanner/{model,policy}.rs`.

- [x] RED with `cargo test -p dev-storage-core runtime_ --locked`. Assert the
      five exact layout keys and prefixes, NVM and fnm `v` forms, Volta bare form,
      numeric ordering (`22.10.0` ahead of `22.9.0`), zero and `u32::MAX`
      components, and rejection of overflow, leading zeros, extra components,
      path separators, non-ASCII, prereleases, aliases and architecture suffixes.
      Assert that a forged untyped or incomplete proof cannot create a validated
      finding. Ordinary absent marker, wrong type and unknown attributes yield
      unverified/unavailable evidence, with no metrics.
- [x] Implement `ProviderScanGroup`, strict `ProviderScanRequest`,
      `RuntimeManager`, `RuntimeLayout`, `RuntimeVersion` and `RuntimeVersionKey`.
      Use the existing `ScanRequestId`, `ScanEpoch` and `ScanMode`. Derive
      manager and spelling from the fixed layout and triple, and keep the cache
      enum and its ordinals intact. Define bounded `RuntimeRootProof` and
      `NodeRuntimesResult` with three manager summaries, five fixed location
      outcomes and up to 32 verified version rows. Test that every validated
      result stays `Protected`, `Unknown` and action-free. Keep evidence and
      diagnostics typed and avoid sending native IDs, raw paths or child names.
- [x] Serialize golden workspace/cache snapshots (including
      initial, partial and completed wire forms) and assert their previous exact
      key sets and values. Assert Node `nodeRuntimes` appears by itself alongside
      empty `workspaces`, and invalid group/null/extra keys fail decoding.
      GREEN with the focused test. Commit `feat(core): define scoped provider and runtime contracts`.

## Task 2 — Version-root accounting in the existing scanner

**Files:** `crates/core/src/scanner/{engine,accounting,diagnostics,model,tests}.rs`,
`crates/application/src/provider_scans.rs`, new
`crates/application/src/provider_scans/runtimes.rs` and its tests.

- [x] RED with `cargo test -p dev-storage-core scan_runtime_ --locked` and
      `cargo test -p dev-storage-application scan_runtime_ --locked`. Synthetic
      versions share file and directory identities across managers and fnm
      layouts. Reverse input ordering and assert the same exclusive owner and
      sum. Assert that a duplicate with a partial owner remains partial and a
      known accounted zero retains ownership evidence. Assert an actual empty
      measured root, a null unmeasured result, logical-complete/allocation-unknown
      and an overflow cannot be confused. Check 32 selected slots succeed and
      a 33rd root never reaches the walker.
- [x] Extend `ScanRoot`/`ScanRootKey` with runtime proofs and keys. Reuse
      `scan_roots_with_diagnostics` and the existing fixed `RootSlot` mapping,
      masked dependencies and 64-byte identity slots. Implement only a runtime
      result projection and checked aggregation by manager. Fold the existing
      independent coverage facts and deduplication references. Publish the shared
      scan total without summing manager and version levels. Preserve the
      workspace projection and the five cache outcomes and diagnostic mappings.
      Reject mixed root kinds before opening a descriptor. Choose the shared
      revalidation counter once from the homogeneous Rust batch and verify
      runtime anchor calls use the runtime counter while cache calls keep 192.
- [x] GREEN with both focused runs. Run
      `cargo test -p dev-storage-core scan_ --locked` and
      `cargo test -p dev-storage-application scan_provider_ --locked` for existing
      overlap, limit, overflow and replay behavior. Commit
      `feat(core): account for Node runtime roots in the shared scanner`.

## Task 3 — Isolated macOS discovery, proof and revalidation

**Files:** `crates/platform/src/macos.rs`, `crates/platform/src/macos/{providers,scanner}.rs`,
new `crates/platform/src/macos/runtime_providers.rs` and
`runtime_providers/tests.rs`, `crates/core/src/scanner/model.rs`.

- [x] RED with `cargo test -p dev-storage-platform runtime_ --locked -- --nocapture`.
      Fixtures cover zero managers, each manager alone, all three, both fnm
      fallback paths alongside XDG, same numeric version at two locations,
      21 versions in one manager, a 25th verified candidate, a 33rd group candidate,
      64/65 parent name calls and 64/65 candidate probes. Assertions distinguish
      EOF from cutoff, bound raw dot/EOF/failed calls, avoid duplicates or unseen
      counts, and verify round-robin selection and numeric sort of collected
      candidates. Include symlinked version parents, alias children, `bin` or
      `node` symlinks, FIFO, nonexecutables, spelling differences, denied
      directories, dataless/mount/attribute omissions and replacements between
      enumeration, proof and revalidation. Assert no unreadable path is
      enumerated and no regular file descriptor is opened.
- [x] Reuse and narrowly share the macOS provider descriptor, metadata and
      credential helpers. Permit up to eight validated home components for the
      Node recipes. Add `ATTR_CMN_ACCESSMASK` to the runtime marker observation
      with equivalent full returned-mask and exact-name validation. Retain typed
      candidates, open only a fixed version-parent name stream, detect identity
      and full-precision parent mtime/ctime drift, collect bounded candidates,
      then verify candidates by manager under the spec's caps. Test a parent
      change with the same identity after listing and after the first proof.
      Drop that layout's selected proofs during discovery. Match home, chain,
      parent fingerprint, version, marker identity and marker permissions again
      before constructing a readable root cursor. Stop or leave roots
      unavailable per the spec. Meter
      Node metadata separately, count discovery attempts against the existing
      entry pool, drop all discovery cursors before traversal and retain the
      existing cache 192/192 counters unchanged.
- [x] GREEN with the focused run. Use temporary fixtures with 21 NVM
      versions, 32 roots across managers with all three fnm layouts, the
      eight-component home, rejected candidates before valid ones, and exact
      budget boundaries. Run Quick and Deep on the valid scenarios. Record
      issued discovery and revalidation calls, examined names, candidate
      checks, verified roots, shared and walker attempts, peak descriptors,
      bounded storage, and each outcome or stop reason. Refuse an apparently complete result on forced
      caps, cancellation or errors. Run
      `cargo test -p dev-storage-platform provider_ --locked` and
      `cargo test -p dev-storage-platform scan_ --locked` for native regressions.
      Keep the real runtime adapter unwired to the application. Commit
      `feat(platform): verify bounded macOS Node runtime layouts`.

**Checkpoint A — isolated engine and discovery.** Review path authority,
proof/revalidation ordering, old scopes and measured cap arithmetic. If valid
21-version and 32-root fixtures cannot fit within the proposed native call
ceilings, document the measured breakdown for human review. Do not weaken
checks or silently change a limit.

## Task 4 — Coordinator integration using a counted synthetic runner

**Files:** `crates/application/src/{lib,scans,provider_scans}.rs`,
`crates/application/src/scans/tests/provider_scans.rs`,
`crates/core/src/scanner/model.rs`.

- [x] RED with `cargo test -p dev-storage-application scan_scoped_provider_ --locked`.
      Assert the legacy and explicit cache starts replay one retained session
      before epoch/busy handling. The same ID with a different group, mode or
      workspace intent conflicts. A distinct stale request retains its existing
      rejection. Simulate lost starts from either group, recover via shared
      status, then replay the original intent without another worker start.
      Use a cancel barrier to assert the worker and ActivityGate remain held
      until actual exit, no new scan or workspace writes while held, and health,
      reads and workspace availability still respond.
- [x] Normalize the old command before `ScanIntent` comparison. Route the
      typed group through the current provider-runner boundary, with a typed
      projection for each group and one coordinator/worker reservation. Keep
      revision, payload limit, unknown outcome recovery and retention logic
      shared. Until Checkpoint B passes, the new production route returns the
      existing bounded unavailable error for either group. The opt-in harness
      supplies counted synthetic runners for both groups. Keep the existing
      legacy route wired to its original runtime boundary.
- [x] GREEN focused run and `cargo test -p dev-storage-application scan_ --locked`.
      Commit `feat(application): preserve scan lifecycle across provider groups`.

## Task 5 — Additive Tauri command and native ACL gate

**Files:** `src-tauri/{build.rs,src/registration.rs,src/scans.rs}`,
`src-tauri/capabilities/default.json`, generated
`src-tauri/permissions/autogenerated/start_provider_scan.toml`, and
`src-tauri/tests/native_acceptance/{acl,mod}.rs`.

- [x] RED with `cargo test -p dev-storage-manager scan_scoped_provider_ --locked`.
      Invoke the real registered handler under MockRuntime. Check
      omitted/unknown group, wrong mode, invalid IDs/epoch,
      null, raw body and extra top-level/inner keys (`path`, `limits`,
      `providers`). The old command still rejects `group`. Each invalid and
      unauthorized invocation has zero worker entries. Main can use both groups
      with the counted synthetic runner and existing query/cancel commands.
- [x] Add only `start_provider_scan`. Use the existing strict envelope and
      actual containing-window guard pattern. Register the handler once and add
      its generated command-specific permission to the existing local `main`
      grant. Add opt-in `scoped-provider-acl` in the current native target,
      using the existing production registrations/context and the existing
      controlled origin fixture. Count commands and worker entries per caller.
      Include all 12 existing commands plus the new start in denial cases for
      child/other webview and unauthorized origin. Exercise the misleading
      `main` label on the wrong containing window as a distinct guard case.
      Require actual ACL denial or the typed guard rejection, positive main
      control for both scoped starts and the legacy start, and unchanged fixture
      configuration on denied calls. Treat absent bridge, timeout and navigation
      failure as inconclusive.
- [x] GREEN with the focused command and the real WKWebView matrix:

  ```sh
  npm run build
  CARGO_TARGET_DIR=target/native-acceptance cargo test -p dev-storage-manager --test native_acceptance --features native-acceptance,tauri/custom-protocol --locked -- --case scoped-provider-acl
  ```

  Record artifact hash, results per caller and worker count. Commit
  `feat(ipc): authorize typed provider starts for the local main window`.

**Checkpoint B — authority before real paths.** Review the strict legacy
wire contract, normalized replay, production permissions and the native ACL
matrix. Continue to Task 6 only with current MockRuntime and explicit native
ACL evidence. Timeout, bridge absence or a blocked desktop leave this gate
open. Do not grant remote or generic filesystem permissions to make QA pass.

## Task 6 — Connect real read-only runtime discovery and measure fixtures

**Files:** `crates/application/src/provider_scans{.rs,/runtimes.rs}`,
`crates/platform/src/macos.rs`, `src-tauri/src/native_runtime.rs`,
`src-tauri/tests/native_acceptance/mod.rs` and new `runtime_smoke.rs`.

- [x] RED with `cargo test -p dev-storage-application scan_runtime_fixture_ --locked -- --nocapture`.
      Drive zero roots after all layouts were checked, every source missing,
      denied plus successful locations, unverified marker, all roots invalid,
      depth, identity, descriptor and diagnostics ceilings, and entry attempt
      boundaries at 24,999/25,001 and 249,999/250,001 total attempts including
      discovery. Check a large first measured manager leaves later verified
      rows `not_attempted`, with real stop and coverage. Block a controlled
      syscall until after cancel and assert that no second worker can start.
      Exercise 32 rows and maximal diagnostics against real serialized payload
      size and terminal reserve without altering legacy projections.
- [x] Wire the new scoped start to the real cache runner and verified Node
      adapter only after B. Reuse the existing
      macOS setup, one worker, one table and in-memory retained result. Add
      native `runtime-smoke`, using a temporary real filesystem, DB and Rust-only
      fixture home. Include roughly 10,000 small files over several directories,
      hard links between versions/managers, symlink aliases, an out-of-scope
      sibling sentinel and a permissions/replacement case. Derive expected
      logical bytes and allocated blocks from fixture metadata by unique identity.
      Assert totals, exclusive contributions and the distinction between policy
      exclusions and incomplete coverage. Verify 21 runtime versions and the
      full 32-root case. Compare fixture manifests/identity metadata before and
      after, and use existing native test tracing to verify excluded entries are
      never followed. Tests never resolve a production runner against real HOME.
- [x] GREEN focused run. Run real smoke and legacy regressions:

  ```sh
  CARGO_TARGET_DIR=target/native-acceptance cargo test -p dev-storage-manager --test native_acceptance --features native-acceptance,tauri/custom-protocol --locked -- --case runtime-smoke
  CARGO_TARGET_DIR=target/native-acceptance cargo test -p dev-storage-manager --test native_acceptance --features native-acceptance,tauri/custom-protocol --locked -- --case provider-smoke
  CARGO_TARGET_DIR=target/native-acceptance cargo test -p dev-storage-manager --test native_acceptance --features native-acceptance,tauri/custom-protocol --locked -- --case scan-smoke
  ```

  Record entries, mode, native calls, cursor attempts, elapsed scanner and
  IPC-to-terminal where available, identity/candidate structure capacity,
  peak descriptor count, encoded bytes and stop reason. No CI wall-time
  assertions or claims about personal caches. Commit
  `feat(platform): connect verified Node runtime measurements`.

## Task 7 — Scope controls and runtime results in Overview

**Files:** `src/lib/{scans,scanFormatting}.ts`,
`src/features/scans/useWorkspaceScan.ts`,
`src/features/scans/DeveloperToolsSection.tsx`,
`src/features/scans/scanTestFixtures.ts`,
their matching tests, `src/views/OverviewView.tsx` and its test,
`src/views/WorkspacesView.tsx` if shared lock/status messaging needs a scope
label. Add `NodeRuntimeResults.tsx` only for the runtime row projection.

- [x] RED with
      `npm run test:run -- src/features/scans/useWorkspaceScan.test.tsx src/features/scans/DeveloperToolsSection.test.tsx src/views/OverviewView.test.tsx src/views/WorkspacesView.test.tsx`.
      Assert keyboard-operable group selection, default JavaScript Caches, no
      start on selection, both modes with zero workspaces, exact typed request
      and one active session. Simulate a lost Node start, stale status and a
      candidate recovery from the other group. Assert one retry with the original
      intent and no cross-group display. Check group selection and configuration
      locks while the worker is live, usable Cancel, and accurate active/recovered
      group labels. Assert recognized lists, duplicate/version labels, empty vs
      unverified vs unavailable vs boundary/cancel notices, help for custom
      locations, and appropriate copy for known zero, counted elsewhere and
      missing allocation. Check accessible names and focus behavior.
- [x] Implement scoped DTO/discriminator handling in `src/lib/scans.ts` and
      the one App-owned controller. Keep Quick/Deep/Cancel on the Overview
      section, add a labelled two-value group selector and use existing list,
      alert and control primitives for manager/version observations. Keep layout
      wrapping and nonintrusive announcements. Omit graphs, new routes, cleanup,
      action estimates and claims about active/default tool versions. Retain
      the original workspace and cache presentation when those scopes run.
- [x] GREEN with the focused command plus `npm run lint` and `npm run build`.
      Commit `feat(ui): select tool scan groups and show runtime observations`.

**Checkpoint C — verified fixture data and new UI.** Inspect the integration
for real adapter authority, preserved cache/workspace behavior, resource
receipts, actual partial totals and scope/payload consistency. Continue to
final native QA only once narrow tests and smoke cases support those claims.

## Task 8 — Whole-branch verification and acceptance

**Files:** `src-tauri/tests/native_acceptance/{mod,geometry}.rs`, new
`runtime_ui.rs`, this plan, and a dated
`docs/superpowers/reviews/YYYY-MM-DD-phase-04-2-node-runtimes-verification.md`.

- [x] Extend the existing opt-in target with `runtime-ui` on controlled
      fixtures. Build current frontend assets before the case. From Overview,
      switch group through DOM activation in native WKWebView, run Quick and Deep with zero workspaces,
      recover/cancel a live scan, and inspect a real complete and partial runtime
      result. Verify no old metrics are relabelled, Workspaces remains reachable,
      and the selected group, evidence, location, coverage and focus remain
      legible in light/dark at 760 × 520, 1100 × 720 and 1600 × 900 CSS at normal
      zoom, with reachability and wrapping at 200% native zoom. Use temporary
      fixture windows and no global macOS preference changes without permission.
      Keep [P03-VOICEOVER](../reviews/2026-10-16-phase-03-scanner-core-verification.md#p03-voiceover)
      deferred. Record what genuinely ran in WKWebView vs automated DOM tests.
- [x] Consolidate gates with the commands below, including explicit cases for
      the opt-in Cargo target. Record commands, commit/artefact, status and any
      inconclusive checks.

  ```sh
  npm run format:check
  npm run lint
  npm run test:run
  npm run build
  cargo fmt --all --check
  cargo clippy --workspace --all-targets --locked -- -D warnings
  cargo test --workspace --locked
  npm run tauri build -- --debug
  CARGO_TARGET_DIR=target/native-acceptance cargo test -p dev-storage-manager --test native_acceptance --features native-acceptance,tauri/custom-protocol --locked -- --case scoped-provider-acl
  CARGO_TARGET_DIR=target/native-acceptance cargo test -p dev-storage-manager --test native_acceptance --features native-acceptance,tauri/custom-protocol --locked -- --case runtime-smoke
  CARGO_TARGET_DIR=target/native-acceptance cargo test -p dev-storage-manager --test native_acceptance --features native-acceptance,tauri/custom-protocol --locked -- --case runtime-ui
  CARGO_TARGET_DIR=target/native-acceptance cargo test -p dev-storage-manager --test native_acceptance --features native-acceptance,tauri/custom-protocol --locked -- --case provider-ui
  CARGO_TARGET_DIR=target/native-acceptance cargo test -p dev-storage-manager --test native_acceptance --features native-acceptance,tauri/custom-protocol --locked -- --case scan-ui
  git diff --check
  ```

- [x] Verify `npm run build` includes `tsc -b`. Compile the production main
      with `cargo build -p dev-storage-manager --bin dev-storage-manager --all-features --locked`.
      Inspect `cargo tree -p dev-storage-manager --edges normal,build,features --locked`,
      targets, `cfg` and inclusion sites, the real `.app` and the read-only mounted
      disk image contents. Verify the test target, fixture override, server,
      instrumentation and marker are absent from the normal product, even with
      all features. Inspect final diff for schema 2, unchanged bundle identifier,
      legacy scan compatibility, absence of binaries/private data and absence of
      content access, commands, user-folder writes, extra authority, telemetry
      or unrelated features. Inspect the normal bundle and record any launch separately. Run
      scoped scans only in the fixture harness because production resolves the real account.
- [x] Capture or present native fixture UI for explicit human visual review
      in both appearances. State `HUMAN VISUAL QA: AWAITING HUMAN REVIEW` until
      granted. Document historical evidence separately, including the Phase 04.1
      real-world numbers, preserve the Phase 05 Dashboard/VoiceOver and Phase 09
      `retiredEpochs` follow-ups, and keep fixture reorganization as maintenance.
      Commit `docs: record Node runtime provider verification` when evidence is
      ready. Update plan checkboxes only for verified work.

- [ ] Verify actual native keyboard selection and focus in the foreground
      `runtime-ui --capture` case. The automated DOM flow and
      `--capture-view` screenshots do not cover this item. The trusted input
      attempt timed out.
- [ ] Record explicit human visual approval after the running app is reviewed.
      Current status is **AWAITING HUMAN REVIEW**.

**Checkpoint D — completion.** Functional, native and explicit human visual
QA are separate gates. Native security failure blocks real integration. Scope
any future push to the branch explicitly authorized for the implementation
task. Do not create a PR, merge, tag, release or begin Phase 04.3 from this plan.
