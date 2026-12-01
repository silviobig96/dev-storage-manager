# Phase 04.1 JavaScript providers verification

**Started:** 2026-12-01.
**Branch:** `feat/phase-04-1-javascript-providers`.
**Base:** `4c336c0e93551db820320b159b9e3b7b21474d94`.
**Reviewed design:** `997f50e856e373698ef6dc69f3913241b8abd3e2`.

## Current status

**FUNCTIONAL QA:** PASS at `eb0fc2e`.
**NATIVE QA:** PASS for the opt-in authorization, smoke, UI, geometry
and agent input checks described below.
**HUMAN VISUAL QA:** PASS by explicit approval on 2026-12-01.
**PHASE 04.1:** ACCEPTED FOR DEVELOPMENT.
**RELEASE ACCEPTANCE:** Not granted. Phase 04.2 has yet to start.

The [plan](../plans/2026-11-30-phase-04-1-javascript-providers.md) preserves
the native ACL gate before connecting the real provider runner. Automated
native filesystem QA uses controlled temporary fixtures. The
[P03-VOICEOVER deferral](2026-10-16-phase-03-scanner-core-verification.md#p03-voiceover)
remains in force through Phase 05.

## Checkpoint A — isolated core and adapter

| Task                                   | Source    | Evidence                                                                                                                                                                                                                          |
| -------------------------------------- | --------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1. Closed catalog and validated report | `5e3db10` | Six focused provider tests and 47 core tests pass. Independent review approved catalog order, the sealed Protected result, and unavailable versus zero.                                                                           |
| 2. Shared scanner root ownership       | `02344fa` | 44 focused scanner tests and 145 workspace tests pass after the coverage fix. Exact discovery attempt carryover, typed root ordering, duplicate/partial and allocation coverage, Yarn admission, and probe cap cutoffs exercised. |
| 3. Native discovery                    | `80859c0` | 12 focused provider tests pass after the Yarn witness fix. Earlier 20 native scanner regressions passed at `f688fdc`. Independent review approved the isolated adapter.                                                           |

Task 1 ran `cargo test -p dev-storage-core provider_ --locked` (RED for the
missing contract, then 6 passed). Two additional failing accounting
consistency tests reproduced invalid measurements before the final GREEN.
`cargo test -p dev-storage-core --locked` passed all 47 tests.

Task 2 ran `cargo test -p dev-storage-core scan_ --locked` (RED for the
missing typed engine API, then 43 passed). Two focused limit tests also
reproduced a revalidation cap and no-measurement cutoff defect before GREEN.
`cargo check --workspace --all-targets --locked`,
`cargo clippy --workspace --all-targets --locked -- -D warnings`, and
`cargo test --workspace --locked` exited 0 at `d234c81` (144 tests).
Independent review found that a later alias could inherit a Yarn-filtered
root's complete coverage despite a wider scope. At `02344fa`, the new
`scan_provider_filtered_directory_alias` regression moved from Completed to
Partial for broader aliases, preserving the original owner's coverage,
one traversal and 64-byte identity slots. The same focused scanner command
passed 44 tests and the workspace suite passed 145 tests across five crates.
Clippy, `cargo fmt --all --check` and `git diff --check` passed on the fix.
Independent re-review closed the finding.

### Native filesystem receipts

Task 3 ran `cargo test -p dev-storage-platform provider_ --locked -- --nocapture`
with an inert adapter for RED, then with the real descriptor adapter for GREEN
(11 passed). The changed-witness and refused 33rd attempt each had a focused
RED/GREEN check. `cargo test -p dev-storage-platform scan_ --locked` passed 20
tests, including workspace no-follow, metadata, cancellation and lifetime
regressions. Workspace tests passed 157 across five crates. Clippy, Cargo
format and diff checks passed on the Task 3 source.

The representative temporary home contains all five valid recipes. The
Classic Yarn marker was discovered on attempt 27. The fixture verifies
both budgets independently and exercises retained witness revalidation.

| Variant              | Discovery calls | Revalidation calls | Discovery attempts | Revalidation attempts | Peak descriptors discovery / revalidation | Result    |
| -------------------- | --------------: | -----------------: | -----------------: | --------------------: | ----------------------------------------- | --------- |
| `npm_cacache`        |              21 |                 28 |                  0 |                     0 | 2 / 2                                     | Verified  |
| `yarn_classic_v6`    |              57 |                 33 |                 27 |                     0 | 3 / 2                                     | Verified  |
| `yarn_modern_global` |              26 |                 28 |                  1 |                     0 | 2 / 2                                     | Verified  |
| `pnpm_store_v10`     |              25 |                 32 |                  0 |                     0 | 2 / 2                                     | Verified  |
| `pnpm_store_v11`     |              25 |                 32 |                  0 |                     0 | 2 / 2                                     | Verified  |
| Total / max          |             154 |                153 |                 28 |                     0 | 3 / 2                                     | No cutoff |

Command `cargo test -p dev-storage-platform provider_all_five_share_fixed_allowances --locked -- --nocapture`
exited 0. Counts are compared with actual issued native call events. The fixture
replaces passwd resolution only. For the same path depth and mount geometry,
the real passwd call would add one call per recipe in each phase. Home depth
and matching-but-invalid Yarn names can change the cost.

Separate cases count EOF and failed reads as one attempt each, refuse call 193
and the 33rd direct Yarn sample, and verify that earlier proofs still use the
revalidation reserve. A blocked read retains its issued debit and drops its
handles after cooperative cancellation. These are Rust tests on macOS.
WKWebView acceptance and representative traversal performance have separate gates.

Independent review found that a matching-name symlink could prematurely end
discovery for Yarn. The fix at `80859c0` retains the first definite exclusion
diagnostic and checks later eligible candidates within the same budget.
`cargo test -p dev-storage-platform provider_yarn_continues_after_matching_symlink --locked`
failed before the fix and passed after it. The test covers both Yarn layouts,
no opening of the excluded entry, and strict exact-witness revalidation.
The focused provider group passed 12 tests; the table above was unchanged.
Platform Clippy and formatting passed. The re-review closed the finding.

## Checkpoint B — shared session and native authorization

Task 4 source `47ddf8a` adds the developer-tools intent to the existing
coordinator. `cargo test -p dev-storage-application scan_provider_ --locked`
went from seven missing contract errors to two passing tests.
`cargo test -p dev-storage-application scan_ --locked` passed 23 tests.
The tests cover zero workspaces, retained replay before epoch checking,
scope conflict, lost response recovery, blocked work after cancel,
five slots through panic and oversized fallback, and unchanged workspace
responses. Seven core contract/encoding tests, workspace all-target
compilation, focused Clippy, format and diff checks passed.

Task 5 source `40896c4` adds exactly one command. Its local-main capability,
actual-parent guard, and strict Tauri envelope keep filesystem authority in
Rust. `cargo test -p dev-storage-manager scan_provider_ --locked` passed
two focused MockRuntime tests after RED on the absent registration.
`cargo test -p dev-storage-manager scan_ --locked --offline` passed nine tests.
`npm run build` prepared the current assets with `tsc -b` and Vite.

Actual graphical WKWebView command at the checkpoint:

```sh
CARGO_TARGET_DIR=target/native-acceptance cargo test -p dev-storage-manager --test native_acceptance --features native-acceptance,tauri/custom-protocol --locked -- --case provider-acl
```

Exit 0. Test executable SHA-256
`43654cd98fc55f9be1447a1b74b8b7d342335a14c28ba0ddd3e10564c6085494`.

| Caller                                         |          Commands | Result                                                                                             | Worker and database                                 |
| ---------------------------------------------- | ----------------: | -------------------------------------------------------------------------------------------------- | --------------------------------------------------- |
| Child webview                                  |                12 | ACL denial before handler                                                                          | Zero worker entries; fixture state and DB identical |
| Other local window                             |                12 | ACL denial before handler                                                                          | Zero worker entries; fixture state and DB identical |
| External origin in a main-labelled webview     |                12 | ACL denial before handler                                                                          | Zero worker entries; fixture state and DB identical |
| Main-labelled webview with wrong actual parent |                12 | Typed guard denial, one handler entry per command                                                  | Zero worker entries; fixture state and DB identical |
| Authorized local main                          | Positive controls | One counted developer-tools invocation, one counted workspace invocation, shared status and cancel | Isolated SQLite; no cache measurement               |

The native matrix includes all eleven inherited commands plus
`start_developer_tools_scan`. It also confirms that an absent bridge and
an unsettled promise are test failures. The external origin came from the
existing controlled loopback listener in the opt-in target. The provider
runner at this checkpoint was synthetic and no production code invoked
probe or measurement. The native picker positive control was outside this
case, as it was in the inherited authorization matrix.

## Checkpoint C — isolated data and real shared measurement

Task 6 source `a57c313` wires the production runner after Checkpoint B.
`cargo test -p dev-storage-application scan_provider_ --locked` passed eight
tests after RED on the unwired runner. The application/core/platform test
command passed 129 tests. Scoped Clippy and formatting passed, including
strict Clippy of the opt-in native target. The only new Cargo edge is the
existing locked libc 0.2.189 as a macOS-only desktop dev dependency, so the
test executable can compile the same fixture adapter by source inclusion.

Review fix `5d817f4` preserves discovery diagnostics when reserving the
identity table fails. It also preserves observed logical zero and null
allocation if cancel arrives after publication of an empty measurement but
before worker finalization. Both regressions failed before the fix.
`cargo test -p dev-storage-application -p dev-storage-core scan_provider_ --locked --no-fail-fast`
then passed 18 tests, plus six core contract and two cancellation-reserve
tests. Focused Clippy, formatting and diff checks passed. Independent
re-review closed both findings.

### Synthetic boundary receipts

`cargo test -p dev-storage-application scan_provider_fixture_budget_ --locked -- --nocapture`
passed 3 tests. The limit clock is controlled. The timer below observes
elapsed time, and the JSON bytes are for a complete deterministic snapshot.
All cases released every cursor. Quick uses 65,536 slots (4 MiB) and Deep
524,288 slots (32 MiB) at 64 bytes per slot.

| Mode  | Requested fixture                 | Issued attempts | Peak cursors | Snapshot bytes | Observed µs | Result                                     |
| ----- | --------------------------------- | --------------: | -----------: | -------------: | ----------: | ------------------------------------------ |
| Quick | 24,999 entry attempts             |          24,999 |            1 |          3,663 |      23,853 | Complete                                   |
| Quick | 25,001 entry attempts             |          25,000 |            1 |          3,702 |      23,236 | Partial, entry limit                       |
| Deep  | 249,999 entry attempts            |         249,999 |            1 |          3,665 |     296,161 | Complete                                   |
| Deep  | 250,001 entry attempts            |         250,000 |            1 |          3,704 |     241,034 | Partial, entry limit                       |
| Quick | 24,999 identities                 |          24,999 |            1 |          3,682 |      22,565 | Complete                                   |
| Quick | 25,001 identities                 |          25,000 |            1 |          3,730 |      22,235 | Partial, identity limit                    |
| Deep  | 249,999 identities                |         249,999 |            1 |          3,690 |     241,403 | Complete                                   |
| Deep  | 250,001 identities                |         250,000 |            1 |          3,738 |     238,025 | Partial, identity limit                    |
| Quick | Depth 7                           |              16 |            8 |          3,645 |         560 | Complete                                   |
| Quick | Depth 9                           |              18 |            9 |          3,714 |         486 | Partial, depth limit                       |
| Deep  | Depth 31                          |              64 |           32 |          3,646 |       3,871 | Complete                                   |
| Deep  | Depth 33                          |              66 |           33 |          3,713 |       3,750 | Partial, depth limit                       |
| Quick | 127 seeded groups and a new group |               0 |            0 |         24,642 |         960 | Partial, diagnostic stop occupies slot 128 |
| Deep  | 127 seeded groups and a new group |               0 |            0 |         24,641 |       5,501 | Partial, diagnostic stop occupies slot 128 |

Each entry-limit case charges one discovery cursor attempt within its exact
total and uses shared identities to avoid masking the entry limit with a
different limit. The identity-limit tests use distinct identities. Both
modes cancel after a discovery sample enters a controlled barrier and retain
the debit, the previously checked missing row and the unattempted rows.
Separate application tests confirm scope isolation, shared gate ownership,
panic/payload fallback and cancellation without an early lease release.

### Native provider smoke

```sh
CARGO_TARGET_DIR=target/native-acceptance cargo test -p dev-storage-manager --test native_acceptance --features native-acceptance,tauri/custom-protocol --locked -- --case provider-smoke
```

Exit 0 on actual Wry. The fixture contained zero workspaces and the SQLite
contents remained unchanged. Each of the two large runs measured all five
variants, including `content-v2`, the admitted Yarn Classic package tree,
the modern Yarn archive, and the two pnpm `files` directories. Expected and
observed values matched at 10,004 unique files, 117 directories, one
deduplicated reference, 40,026 logical bytes and 40,976,384 observed allocated
bytes. Allocation expectation is derived from this fixture's metadata.
The fixed config, index, project and archive exclusions were outside totals.

| Fixture                             | Mode  | Shared attempts | Native calls discovery / revalidation | Peak descriptors | Worker / IPC-to-terminal ms | Snapshot bytes | Outcome                                            |
| ----------------------------------- | ----- | --------------: | ------------------------------------- | ---------------: | --------------------------- | -------------: | -------------------------------------------------- |
| All five absent                     | Quick |               0 | 85 / 0                                |                2 | 3 / 75                      |          3,297 | Completed empty discovery, unavailable measurement |
| All five valid, 10,004 unique files | Quick |          10,237 | 138 / 163                             |                3 | 295 / 357                   |          5,505 | Complete within policy                             |
| Same large fixture                  | Deep  |          10,237 | 138 / 163                             |                3 | 281 / 356                   |          5,504 | Complete within policy                             |
| One denied, one valid               | Quick |               2 | 91 / 30                               |                2 | 5 / 61                      |          3,827 | Partial, four observed logical bytes               |
| Worker held inside fixture I/O      | Deep  |               1 | 91 / 30                               |                2 | 61 / 96                     |          3,904 | Cancelled after release                            |

Each large run had two charged discovery cursor attempts within the shared
10,237. The identity table is bounded to 65,536 slots (4 MiB) in Quick and
524,288 slots (32 MiB) in Deep at 64 bytes per slot. The all-absent run
skips the DFS and has no identity table allocation. These are structure
bounds rather than process RSS. Every case returned with zero live fixture
descriptors. Durations are observations of these temporary inputs only.
Test executable SHA-256
`63226c75d2f0211ad9db0dbc44449c175cae04c6bd1f2ea16920a345090ead7e`.
This run preceded a test-only Clippy adjustment. Task 8 repeats the case
on the integrated artifact.

### Frontend behavior

Task 7 source `9bc19f8` adds explicit tools controls to Overview and
keeps the original scoped request through uncertain recovery. The seven
focused frontend test files passed 123 tests after the failing behavior
checks. Lint and production assets passed. The fix at `e546316` blocks
direct replay while a different known worker is live and avoids describing
an all-missing response as a measurement. Its two regressions failed before
the fix, then 64 focused tests, ESLint and Prettier passed. The independent
re-review approved both findings.

## Checkpoint D — integrated verification

### Functional and build gates

The following gates exercised product source `e546316`. The opt-in native
target is separate from the standard Rust suites.

| Command                                                                                | Result                                                                                            |
| -------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------- |
| `npm run format:check`                                                                 | Exit 0                                                                                            |
| `npm run lint`                                                                         | Exit 0                                                                                            |
| `npm run test:run`                                                                     | Exit 0, 194 tests in 16 files                                                                     |
| `npm run build`                                                                        | Exit 0, includes `tsc -b`, then 54 Vite modules                                                   |
| `cargo clippy --workspace --all-targets --locked -- -D warnings`                       | Exit 0                                                                                            |
| `cargo test --workspace --locked`                                                      | Exit 0, 170 tests and doc-tests. Application 36, core 56, desktop 19, persistence 20, platform 39 |
| `npm run tauri build -- --debug`                                                       | Exit 0, normal macOS app and DMG                                                                  |
| `cargo build -p dev-storage-manager --bin dev-storage-manager --all-features --locked` | Exit 0, normal main with all Cargo features                                                       |

The package manager emitted the existing user-level `python` config advisory.
Vitest reported jsdom environment timing, with all tests passing.

### Exclusion from the application bundle

`cargo metadata --offline --locked --no-deps --format-version 1` identifies
one normal bin and a separate `native_acceptance` target of kind `test`
requiring the explicit feature. The temporary home adapter and descriptor
instrumentation compile under `cfg(test)`. The native case module, loopback
origin listener and controlled fixtures are reached only from that test
target. `cargo tree -p dev-storage-manager --locked --offline --all-features --edges no-dev --depth 1`
confirms the direct test dependencies are absent from the normal desktop
target graph. The added libc edge reuses the locked version. No lockfile
package versions changed.

The app bundle contains Info.plist, the normal executable and its icon. The
DMG was mounted read-only, inspected and ejected. It contains the identical
normal application, Applications link and presentation metadata. There are
no native test or fixture payloads in either bundle, and the exclusive QA
marker is absent from both normal executables and the DMG copy. The normal
app identifier is `io.github.silviobig96.devstoragemanager`. SQLite code and
migrations are unchanged and the functional tests verify schema 2.

| Artifact                          | SHA-256                                                            |
| --------------------------------- | ------------------------------------------------------------------ |
| Normal app and DMG app executable | `784154c5f3d6bf1eafe1965d0a5961bc369482263203639fb437b408f713d840` |
| Normal main with all features     | `e43995464e7a8eaba5fd4f4925d4b871140cdb24eb0186250cef870fcf2da013` |
| Debug DMG                         | `bf13d57ec13e3741e05a6e9c56960c435c43a83b09668d30b4c7a4703f2c4400` |

### Integrated WKWebView cases

Native cases used the opt-in target with production registration. The
following command ran with each case argument:

```sh
CARGO_TARGET_DIR=target/native-acceptance cargo test -p dev-storage-manager --test native_acceptance --features native-acceptance,tauri/custom-protocol --locked -- --case provider-acl
CARGO_TARGET_DIR=target/native-acceptance cargo test -p dev-storage-manager --test native_acceptance --features native-acceptance,tauri/custom-protocol --locked -- --case provider-smoke
CARGO_TARGET_DIR=target/native-acceptance cargo test -p dev-storage-manager --test native_acceptance --features native-acceptance,tauri/custom-protocol --locked -- --case provider-ui
CARGO_TARGET_DIR=target/native-acceptance cargo test -p dev-storage-manager --test native_acceptance --features native-acceptance,tauri/custom-protocol --locked -- --case scan-smoke
CARGO_TARGET_DIR=target/native-acceptance cargo test -p dev-storage-manager --test native_acceptance --features native-acceptance,tauri/custom-protocol --locked -- --case scan-ui
CARGO_TARGET_DIR=target/native-acceptance cargo test -p dev-storage-manager --test native_acceptance --features native-acceptance,tauri/custom-protocol --locked -- --case inherited-layout
```

| Case               | Actual result                                                                                                                                                                                                                                                                                                                  |
| ------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `provider-acl`     | Exit 0. All 12 commands passed the same child, other, external and actual-parent matrix as Checkpoint B. Fixture DB/status and unauthorized worker counters remained unchanged.                                                                                                                                                |
| `provider-smoke`   | Exit 0. The five variants, exact 40,026 logical and 40,976,384 allocated bytes, 10,004 unique files, 10,237 attempts, 138/163 native calls, and peak three descriptors held in both modes. The integrated Quick worker/IPC times were 299/383 ms. Deep was 284/373 ms. All-missing, denied and cancellation cases also passed. |
| `provider-ui`      | PASS in a foreground LaunchServices test wrapper after addressing harness visibility. Quick 30 bytes, Deep partial 4 bytes, cancellation while the worker stayed alive, focus restoration to Deep, workspace Quick 14 bytes, and a fresh tools Quick 30 bytes before geometry.                                                 |
| `scan-smoke`       | Exit 0. Production workspace factory and actual Wry, 14 bytes each mode, schema 2, unchanged temporary SQLite and sentinel.                                                                                                                                                                                                    |
| `scan-ui`          | PASS in the foreground wrapper with visible polling and no snapshot recovery. Quick partial 14 bytes and Deep complete 28 bytes. Workspace dialog and focus DOM checks, geometry and persistence checks passed.                                                                                                                |
| `inherited-layout` | Exit 0. Overview and Workspaces each adapted at the three CSS sizes, both themes and real 200% zoom, with empty and populated settings.                                                                                                                                                                                        |

The first integrated artifact had SHA-256
`f86964d1aa27797d0aa77c0d41c1edf812f19283971d521dd3fa20cd004541c6`.
It provided ACL, provider smoke, workspace smoke and inherited-layout receipts.
The first direct UI invocations timed out waiting for visible results.
In a diagnostic foreground run the provider backend finished with the expected
Deep partial result after geometry, while the webview had
`visibilityState=hidden` and retained its validating status. This identified
the harness order relative to the app's visibility-gated polling. The test
now finishes user-flow checks before changing geometry, and measures a
fresh genuine provider result for layout. Its DOM selectors identify the
five provider measurement rows separately from the aggregate rows.

The updated test target at `08229b7`, SHA-256
`48dd8bc69631089a470859ae6538f305bf356d9be27928377b10e260622c0910`,
passed `provider-ui` and `scan-ui` with the actual target executable copied
unchanged into a temporary local .app for foreground launch with
`open -n -W … --args --case provider-ui` and `--case scan-ui`.
Production UI, polling and permissions were identical between these
native cases. No visibility workaround was added to production.

The provider UI accepted real WK `pageZoom=2` at 760 × 520, 1100 × 720 and
1600 × 900 CSS pixels in both window appearances and at the maximized sizes
on this Mac, restoring zoom afterwards. At normal zoom, measured content
widths were 544, 828 and 1328 CSS pixels respectively. Visible controls and
rows fit without horizontal overflow. Scan activation, cancellation and
focus return in that matrix were DOM-driven in actual Wry.

Two local fixture captures at native `pageZoom=1` used per-window light and
dark, with the same 30 logical bytes and five measured variants. The capture
viewport was 1080 × 688 CSS pixels, separate from the window raster.
PID-targeted macOS key events arrived as trusted `Tab` and `Shift+Tab` in
each Wry window. Focus went from Quick to Deep and back to Quick. These
captures and key events establish agent preflight only. No global system
appearance or accessibility preference was changed.

### Final review and fresh product receipts

The final whole-branch review from `4c336c0` found three issues. The
scoped re-review at `eb0fc2e` verified all three corrections:

- Provider rows show the exact fixed structural evidence when returned.
  The native assertion identifies each evidence row and reads its Logical
  value separately from allocated bytes.
- A known sync-root candidate is excluded without opening it during the
  bounded Yarn sample. A later admissible witness can still verify the
  root. Exact-witness revalidation and incomplete native metadata stay
  fail-closed.
- When a candidate uses the 192nd call, the following untouched candidate
  is `not_attempted`. Discovery and revalidation preserve the previous
  measurements, a typed limit diagnostic and partial coverage.

Focused RED/GREEN covered each branch. A final TypeScript pass caught and
then verified the correction of an optional-row lookup in an evidence test.
On `eb0fc2e`, `npm run format:check`, `npm run lint`, `npm run test:run`,
`npm run build`, `cargo fmt --all --check`,
`cargo clippy --workspace --all-targets --locked -- -D warnings`,
`cargo test --workspace --locked` and `git diff --check` exited 0.
The final suites contain 195 frontend tests in 16 files and 173 Rust tests,
plus doc-tests. Rust counts are 38 application, 56 core, 19 desktop,
20 persistence and 40 platform. The frontend build ran `tsc -b`.
Opt-in native Clippy with the same features and `-D warnings` also passed.

The updated native executable SHA-256 was
`f777e663c5f91a93d37f5f00753feb2b670b7f0d7d3a825f44cdf453402d1d2b`.
The binary built using the explicit opt-in Cargo command ran
`--case provider-acl`, `--case provider-smoke` and `--case provider-ui`
on macOS. All three returned PASS. The final UI case used the foreground
temporary .app wrapper again. It repeated exact observed values and
evidence, partial/cancelled states, independent workspace scope and the
six-cell native matrix plus maximize. The final measured Quick/Deep
fixture receipts were 314/368 ms and 283/365 ms worker/IPC respectively.
Counts and bytes remained identical. The absent, denied and cancelled
cases retained their previous outcome distinctions and descriptor bounds.

Refreshed light/dark captures used the final Wry artifact and the measured
30-byte fixture. Both were 1100 × 688 CSS pixels at native zoom 1,
independently of the 1100 × 720 window dimensions. The separate trusted
Tab and Shift+Tab checks again reached Deep and returned to Quick.
Captures are local and excluded from Git.

The review also records minor coverage opportunities for a blocked worker
publishing an oversized live update and for a failed report first publishing
an observation at finish. The ACL receipt can print the asserted individual
handler delta alongside its existing cumulative count. These do not change
the verified behavior or the separate Phase 05 VoiceOver obligation.

### Final artifact inspection and scope

`npm run tauri build -- --debug` and
`cargo build -p dev-storage-manager --bin dev-storage-manager --all-features --locked`
both exited 0 at the final product revision. The updated DMG was mounted
read-only, compared with the identical regular app and ejected. The
identifier and the three application files matched the earlier inspection.
Cargo target/dependency shape and the shipping resource paths stayed the
same. The test marker and capture marker are present in the opt-in target
and absent from the normal and all-features executables.

| Final artifact at `eb0fc2e`       | SHA-256                                                            |
| --------------------------------- | ------------------------------------------------------------------ |
| Normal app and DMG app executable | `3325c0d7ab237a3222a1ba5ec49b92f602b7ec465050d9948e080a3af6d1eff2` |
| Normal main with all features     | `39fd713b66f1e1f5db2547e94114b2a4384c5f55fa55974730ff8aca82b5e114` |
| Debug DMG                         | `eff237bbf8d6abd4a3e86924b64b42744eaf820b47675adfdd266d925ac91de1` |

Scope review compared the complete change against `4c336c0`. Schema 2
and the existing bundle identifier are preserved. The scan API adds only
the approved local-main start; shared status and cancellation remain.
The native adapter observes metadata and stays within the five fixed
recipes. No payload reads, content writes, cleanup, subprocess commands,
networking, telemetry, extra capabilities, personal data or later-phase
providers were added. The already locked libc version is the only new
direct dev edge. The product creates no provider history or migration.

## Human acceptance decision

On **2026-12-01**, after running Quick and Deep against their own caches and
sharing the aggregate results, the human explicitly approved Phase 04.1 with
**“aprobado”**. Human visual QA passes and Phase 04.1 is accepted for
development. Release acceptance remains ungranted.

Functional and native QA retain their recorded results and scope. This
documentation closeout ran no product test suites. The earlier evidence
retains its original acceptance status at the time of each check.

### Voluntary human scan observations

These aggregates reflect the values shown by the app during the human's
voluntary run on real caches. They are separate from the automated fixture
benchmarks. The underlying filesystem was not independently verified, and
elapsed time was not measured for either run.

| Mode  | Traversal attempts | Measured files | Observed logical bytes | Observed allocated bytes | Outcome                            |
| ----- | -----------------: | -------------: | ---------------------: | -----------------------: | ---------------------------------- |
| Quick |             25,000 |          8,669 |          4,684,960,814 |            4,703,006,720 | Partial, entry limit reached       |
| Deep  |            240,486 |        217,945 |          9,796,888,600 |           10,396,774,400 | Complete within the declared scope |

Quick measured npm partially and did not measure pnpm v10 or v11.
Deep reported the following allocation by provider:

| Provider variant | Observed allocated bytes |
| ---------------- | -----------------------: |
| npm              |            5,927,231,488 |
| pnpm v10         |            2,095,550,464 |
| pnpm v11         |            2,373,992,448 |
| **Total**        |       **10,396,774,400** |

The three provider allocations add up to the displayed Deep allocation total.
Deep reported both Yarn Classic and modern Yarn default locations absent.

### P04-SCAN-SCALABILITY

Quick used its full entry budget. Deep used about 96.2% of its 250,000-attempt
budget. These are capacity observations within the declared limits. Evaluate
explicit tool-group scope and bounded budgets in Phase 04.2. Any increase
requires evidence and review.

### P05-DASHBOARD-PRESENTATION

In Phase 05, strengthen result hierarchy, per-tool breakdowns, iconography and
expandable technical details. The Phase 04.1 closeout preserves the current
Overview presentation.

### Inherited follow-ups

Resolve [P03-VOICEOVER](2026-10-16-phase-03-scanner-core-verification.md#p03-voiceover)
before accepting Phase 05. Bound `retiredEpochs` before the Phase 09 monitor
while preserving stale-response rejection. Reorganize the native fixtures
as maintenance. See the
[Phase 03 technical debt follow-ups](2026-10-16-phase-03-scanner-core-verification.md#technical-debt-follow-ups).
