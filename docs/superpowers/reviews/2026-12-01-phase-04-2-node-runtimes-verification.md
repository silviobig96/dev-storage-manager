# Phase 04.2 Node Runtimes verification

Implementation started on 2026-12-01 in the normal
`feat/phase-04-2-node-runtimes` checkout. Reviewed design
`5a1d2c84fbd0d10244df518c537021b6e01bf41a` builds on
`700adc018c975db122b29c11d2b1e224dca9a1b9`.

## Task 1 — Catalog, proof and wire contracts

The initial implementation is `1bbd242`. Independent review identified
three gaps. Serde accepted tagged objects for unit enum fields when decoding
an IPC-like JSON Value, a snapshot could own workspace rows and a provider
projection simultaneously, and proof spelling was recorded as an unbound
boolean. The fixes in `29463fc` require strings for mode and group, put
workspace rows inside the scope enum, and bind each raw observed name to the
exact layout and version when sealing the proof. The scoped re-review
verified all three corrections. No runtime runner is wired by this task.

| Command                                                          | Evidence on the Task 1 fixes                                                                                                            |
| ---------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------- |
| `cargo test -p dev-storage-core runtime_ --locked`               | 8 passed. Tests cover canonical names, catalog layout, proof binding and policy, caps, strict request decoding and exclusive snapshots. |
| `cargo test --workspace --locked`                                | 181 unit tests and 2 compile-fail doctests passed.                                                                                      |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | Exit 0.                                                                                                                                 |
| `cargo fmt --all --check`                                        | Exit 0.                                                                                                                                 |
| `git diff --check`                                               | Exit 0.                                                                                                                                 |

Golden snapshots cover initial, partial and complete responses for both
legacy scopes. The JSON `Value` tests cover strict request decoding. Actual
handler dispatch and the WKWebView ACL matrix belong to Checkpoint B.

## Task 2 — Shared scanner and version accounting

Source `50dfe90` adds typed runtime roots, homogeneous root batches, a
single runtime revalidation allowance and checked exclusive manager totals.
Review found that an exact-cap EOF could start the following root and that
a rejected row could leave the group and manager totals out of agreement.
Source `d4295ae` stops before the following anchor, preserves the previous
root's coverage, and rejects a contradictory projection before publication.
The scoped re-review passed both corrections.

- `cargo test -p dev-storage-core scan_ --locked` passed 53 scanner tests.
- `cargo test -p dev-storage-application scan_provider_ --locked` passed 11 cache/provider tests.
- Full affected-crate tests passed 71 core tests, 45 application tests and two doctests.
- Scoped Cargo formatting, Clippy and diff checks passed.

## Checkpoint A — Bounded native discovery

The platform fixtures used a canonical temporary home with eight path
components. Account lookup ran normally. Only the isolated fixture path
was probed. Issued native calls were counted inside the syscall wrapper.
The counters include failed calls, identity checks, raw dot reads and EOF.

| Fixture (both Quick and Deep) | Logical / raw name reads | Candidates / roots | Discovery / revalidation calls | Walker attempts | Peak descriptors | Logical bytes |
| ----------------------------- | -----------------------: | -----------------: | -----------------------------: | --------------: | ---------------: | ------------: |
| 21 NVM versions               |                  22 / 24 |            21 / 21 |                      324 / 924 |              84 |                3 |            21 |
| 32 roots, all five layouts    |                  37 / 47 |            32 / 32 |                    579 / 1,428 |             128 |                3 |            32 |

The distributed fixture selected 24 NVM, 3 XDG fnm, 2 legacy fnm,
1 Apple-data fnm and 2 Volta roots. Discovery issued 25 account/home calls in
each fixture. The 32-root run used 111 listing calls, 404 proof calls, and
39 final fingerprint checks. Discovery attempts were included in the entry
pool, for totals of 106 and 165. Each selected version measured its one-byte
marker. Discovery and traversal returned with no open fixture descriptors.

The 21-root run stored 336 of 512 allocated candidate bytes and 8,232 of
10,344 proof bytes. The 32-root run stored 512 of 768 candidate bytes and
12,944 of 12,944 proof bytes. The maximum enumeration produced 320 typed
candidates (5,120 bytes). It attempted 64 proofs and used 1,324 issued calls.
These are bounded structure sizes, independent of process RSS.

Other cases reached the 24/32 root caps and the 64th read or proof, including
63 rejected markers before a valid candidate. A 64-name listing without EOF
kept its unseen count unknown. In two exact-call tests, metered fixture fstat
prefixes of 1,472 and 2,004 calls left 64 discovery and 44 revalidation calls
to exercise the full adapter. The final legitimate operations reached 1,536
and 2,048 respectively. The next operation was rejected before a native call.
Independent interrupted cases at 1,535 and 2,047 each issued one call, then
stopped without authenticating another root. These artificial prefixes
exercise enforcement and are excluded from the measurements in the table.

Source `4919cf7` introduced the isolated native adapter. Review found a
selection-quota defect when discarding already selected roots after parent
drift. Fix `b92ff9f` counts retained roots for quotas while keeping issued
candidate attempts charged. The independent re-review verified that all 24
valid fnm roots were selected after invalidation and that eight NVM roots
could fill the remaining group slots. The measured call counts above stayed
the same.

| Command                                                                      | Result                                                             |
| ---------------------------------------------------------------------------- | ------------------------------------------------------------------ |
| `cargo test -p dev-storage-platform runtime_ --locked -- --nocapture`        | 19 native fixture tests passed.                                    |
| `cargo test -p dev-storage-platform provider_ --locked`                      | 13 cache regressions passed with the original 192-call allowances. |
| `cargo test -p dev-storage-platform scan_ --locked`                          | 20 native scanner regressions passed.                              |
| `cargo test -p dev-storage-platform --locked`                                | 59 tests passed.                                                   |
| `cargo fmt -p dev-storage-platform --check`                                  | Exit 0.                                                            |
| `cargo clippy -p dev-storage-platform --all-targets --locked -- -D warnings` | Exit 0.                                                            |

Checkpoint A passed. The real runtime adapter stays outside the production
start path until Checkpoint B passes.

## Checkpoint B — Scoped IPC and WKWebView authorization

Sources `ba60c19`, `e71fff3` and `4bb6df2` normalize cache starts to one
replay identity, add the single `start_provider_scan` grant to the local
main webview, and require installed scoped runners before either explicit
group can enter the coordinator. The existing legacy route was still
configured with its original runner. The new production entry had no
runner pair. The isolated test application used counted synthetic runners.

- `cargo test -p dev-storage-application scan_scoped_provider_ --locked`
  passed four tests, including bidirectional replay, held cancellation
  and known zero, disabled-route rejection and bounded publication.
- `cargo test -p dev-storage-application scan_ --locked` passed 43 tests.
  The full application suite passed 49.
- `cargo test -p dev-storage-manager scan_scoped_provider_ --locked`
  passed three actual-dispatch MockRuntime tests. Raw bodies and extra
  envelope and request keys were rejected with no prior runner invocation.
  `cargo test -p dev-storage-manager --lib --locked` passed 22 tests.
- `npm run build` passed with `tsc -b`.

The following command exited 0 at `4bb6df2`, after review of the
disabled-route guard. Actual native executable SHA-256
`33863359d682b138557e3604bb3b51bf009c8b32d80bc9b47bb994374a3c5aba`.

```sh
CARGO_TARGET_DIR=target/native-acceptance cargo test -p dev-storage-manager --test native_acceptance --features native-acceptance,tauri/custom-protocol --locked -- --case scoped-provider-acl
```

| WKWebView caller                           |          Commands | Outcome                                                                  |
| ------------------------------------------ | ----------------: | ------------------------------------------------------------------------ |
| Untrusted child                            |                13 | ACL denial with zero handler entries.                                    |
| Other local window                         |                13 | ACL denial with zero handler entries.                                    |
| Controlled loopback origin in main webview |                13 | ACL denial with zero handler entries.                                    |
| Main label in the wrong containing window  |                13 | Typed actual-parent denial with one handler entry per command.           |
| Authorized local main                      | Positive controls | One workspace, two cache (legacy and scoped), and one Node runner entry. |

Each denied call left the SQLite fixture and retained scan unchanged and
entered no worker. The harness checks that a missing bridge or an
unsettled promise cannot count as a denial. Checkpoint B passed before
any real scoped start was connected.

## Checkpoint C — Fixture measurements through IPC

The three opt-in Wry cases `runtime-smoke`, `provider-smoke` and
`scan-smoke` passed using the same Cargo invocation as Checkpoint B with
the corresponding `--case`. Executable SHA-256
`110bfabbcd4a6a780d16e013f65cd7b8ebd17f9eefc633c56f52627237391c9e`.
The runtime smoke uses a test-only home and no configured workspaces. An
independent no-follow metadata oracle matched the session, manager and
version contributions. Scope canaries, file metadata and SQLite state were
unchanged. The fixture contains internal global packages, same-version fnm
layouts, and hard links within and across versions and managers.

| Node fixture                             | Mode  | Attempts | Discovery / revalidation calls | Peak FDs | Worker / IPC ms | Snapshot bytes | Result                                   |
| ---------------------------------------- | ----- | -------: | -----------------------------: | -------: | --------------: | -------------: | ---------------------------------------- |
| All fixed roots missing                  | Quick |        0 |                         22 / 0 |        2 |          1 / 91 |          1,918 | Empty discovery, measurement unavailable |
| 21 roots                                 | Quick |      106 |                      316 / 756 |        3 |       455 / 502 |         17,446 | Complete                                 |
| 21 roots                                 | Deep  |      106 |                      316 / 756 |        3 |       215 / 289 |         17,445 | Complete                                 |
| 32 roots with 10,000 small payload files | Quick |   10,398 |                    572 / 1,172 |        4 |       602 / 658 |         26,689 | Complete                                 |
| Same large fixture                       | Deep  |   10,398 |                    572 / 1,172 |        4 |       611 / 705 |         26,688 | Complete                                 |
| One denied and one measured              | Quick |        8 |                        96 / 36 |        3 |          3 / 58 |          3,376 | Partial, seven logical bytes observed    |
| Parent changed during revalidation       | Deep  |        9 |                       109 / 62 |        3 |         11 / 62 |          4,154 | Partial, seven logical bytes observed    |
| Cancel with discovery call held          | Deep  |        1 |                         29 / 0 |        3 |       122 / 160 |          2,062 | Cancelled after the held call returned   |

The 21-root fixture measured 21 unique files, 147 logical bytes and 86,016
allocated bytes in both modes. The large fixture measured 10,033 unique
files, 90,261 logical bytes and 41,095,168 allocated bytes, with four
deduplicated references and one excluded link. Its discovery used 38 of
the shared attempts and its total native calls including the walker were
168,549. Candidate storage used 512 of 768 bytes. The table sizes were
4 MiB Quick and 32 MiB Deep, with 64-byte slots. Every run returned with
zero live descriptors. These measurements describe the fixtures only.

The inherited cache smoke still measured 10,004 unique files and 40,026
logical bytes using 138/163 discovery/revalidation calls in both modes.
The workspace smoke measured 14 logical bytes in each mode, with schema 2
and unchanged fixture state. Neither regression resolved personal roots.

### Reviewed integration and frontend

Real wiring first appears in `de0ae40`, after Checkpoint B. Review and fix
`cd5624d` distinguish an interrupted anchor from a later unattempted root
and use runtime-specific wording for missing marker evidence. Five focused
fixture tests passed before the fix and six after it. Boundary fixtures
exercise 24,999 versus 25,001 and 249,999 versus 250,001 attempts, including
discovery, and cover identity, depth, descriptors and diagnostics. A
32-version stress receipt encoded 51,474 live bytes with 127 diagnostic
groups, and 51,638 terminal bytes with 128, within the 128 KiB ceiling.

Frontend sources `7e0c3dd`, `9becc52` and `82b4171` add the accessible scan
group selector and distinguish pending, current and retained scope. The
review corrections preserve direct navigation to an active workspace scan
and suppress stale cache scope labels. Native flows confirm the UI can start
both modes with zero workspaces, preserve the displayed scope across
switches and recover the actual active Node session after a reload.
Checkpoint C passed.

## Checkpoint D — Consolidated verification

All implementation tasks are in source. Automated functional, native
fixture and packaging verification passed. **Trusted native keyboard
verification remains pending. HUMAN VISUAL QA: AWAITING HUMAN REVIEW.**
Phase 04.2 remains awaiting acceptance.

| Command                                                                                | Result                                                                 |
| -------------------------------------------------------------------------------------- | ---------------------------------------------------------------------- |
| `npm run format:check`                                                                 | Exit 0.                                                                |
| `npm run lint`                                                                         | Exit 0.                                                                |
| `npm run test:run`                                                                     | 210 frontend tests passed across 16 files.                             |
| `npm run build`                                                                        | Exit 0, including `tsc -b` before the Vite build.                      |
| `cargo fmt --all --check`                                                              | Exit 0.                                                                |
| `cargo clippy --workspace --all-targets --locked -- -D warnings`                       | Exit 0.                                                                |
| `cargo test --workspace --locked`                                                      | 229 unit tests and two doctests passed after the final diagnostic fix. |
| `npm run tauri build -- --debug`                                                       | Exit 0, produced the debug app and DMG.                                |
| `cargo build -p dev-storage-manager --bin dev-storage-manager --all-features --locked` | Exit 0.                                                                |
| `git diff --check`                                                                     | Exit 0.                                                                |

The branch-wide independent review found no critical or important defects.
It identified a diagnostic that attributed both a selection quota and a
proof-check quota to the latter. A focused failing test and `21f9a43`
corrected the copy while preserving the code and budgets. The scoped
re-review verified the correction and the test-only capture mode in
`29f3a1b`.

### Actual WKWebView verification

The opt-in Cargo invocation from Checkpoint B was used with
`scoped-provider-acl`, `runtime-smoke`, `provider-smoke` and `scan-smoke`.
The remaining three cases used the exact test executable in a temporary
foreground bundle with the commands described below. At `82b4171`, all
seven cases passed in their supported launch modes. Test executable
SHA-256 `87a8c75effb5d587bd2bbeb2ecf5a0fcff04faa5c236f584cdf21eb66683ade0`.

| Case                  | Observed result                                                                                                                                                                                                       |
| --------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `scoped-provider-acl` | 13 commands denied for each unauthorized caller with zero worker entries. Authorized synthetic controls passed.                                                                                                       |
| `runtime-smoke`       | Independent oracle matched exclusive measurements and totals. Missing, partial, changed and cancelled cases passed.                                                                                                   |
| `runtime-ui`          | Quick 22 logical bytes, Deep partial 6 bytes. The reloaded UI recovered the held session, cancelled the same worker and restored focus. Group switches masked the other group's data without starting another worker. |
| `provider-smoke`      | All five cache layouts preserved exact measurements and original probe allowances.                                                                                                                                    |
| `provider-ui`         | Quick 30 bytes and Deep partial 4 bytes. Held cancellation, focus restoration and subsequent independent workspace scan passed.                                                                                       |
| `scan-smoke`          | Both modes measured 14 bytes with schema 2 and unchanged fixture state.                                                                                                                                               |
| `scan-ui`             | Quick partial 14 bytes, Deep complete 28 bytes. Controlled stopping retained a live worker and the configuration lock until exit. Dialog focus was verified through DOM activation.                                   |

Direct terminal launch was intermittently backgrounded after geometry,
with `document.visibilityState` hidden. The ordinary poll correctly waited
for visibility. A byte-identical foreground test wrapper passed all three
UI cases with polling active. The wrapper was launched using
`open -n -W --stdout LOG --stderr LOG FIXTURE.app --args --case CASE`.
These are actual Wry tests with DOM interaction, not evidence of physical
keyboard input. Native size/zoom checks passed at 760 × 520, 1100 × 720 and
1600 × 900 CSS pixels in both appearances, plus maximize. WK returned
native pageZoom 2.0 and later 1.0. Controls and long paths remained
reachable without horizontal overflow.

After the final diagnostic and capture changes, `runtime-smoke` and the
foreground `runtime-ui` case passed again at `29f3a1b`. The executable
SHA-256 was `a9829caf79c04d29667dc6761e00f594791ab6a371fee08b9682272b6ac66859`.
Opt-in Clippy for the native target with the same features and
`-D warnings` passed.

### Captures and remaining acceptance

Both light and dark captures show the native fixture window at WK
pageZoom 1.0 and a measured Quick result of 22 logical bytes. The fixture
used Wry executable SHA-256
`03747567fddd4ba10d5d9f699e74430e17fa6487bcd9a7a823cc609098a6ce02`.
The local screenshots are outside Git. The capture mode uses DOM
activation to prepare the fixture in each per-window appearance and
explicitly reports trusted keyboard input as unverified.

The trusted-keyboard case reached its ready state but timed out without
an accepted native group selection. The desktop interaction tool also
timed out. To complete this item, open the checked native fixture in the
foreground with `--case runtime-ui --capture dark`. Use the physical
keyboard on the focused Scan group to select Node Runtimes. After Quick
results appear, use Tab and Shift+Tab to move between Quick and Deep.
The fixture requires trusted key and change events, and confirms that
selection itself started no scan. Human visual approval is separate.
VoiceOver remains deferred as P03-VOICEOVER until Phase 05.

### Production package and scope review

Cargo metadata identifies `native_acceptance` as a test target requiring
`native-acceptance`. The fixture-home override and runtime test tracing
are test-only and the loopback server lives under the test target.
`cargo tree -p dev-storage-manager --edges normal,build,features --locked`
and source inclusion checks confirm production has its existing
dependencies and no fixture route. The normal main compiled with
all features. The DMG was mounted read-only, its app matched the local
bundle, and the image was detached. The app contains the executable,
Info.plist and icon. The QA and capture markers were present in the
test executable and absent from both shipping and all-features
executables. The normal bundle was inspected without launching it
against saved personal configuration.

| Artifact                                                 | SHA-256                                                            |
| -------------------------------------------------------- | ------------------------------------------------------------------ |
| Normal debug app executable, matching the app in the DMG | `3b4407d3877112b6f4381cebd1a6a891c9c4ed61078de03abc1112775af4599d` |
| Normal executable built with all features                | `fdc25f0f9921c370572e1dca0c5b4d11cc528c295f60c12bcdff3350ca8f8632` |
| Debug DMG                                                | `3ba8715a496aeba5fa029337991c1320de436fe85a1b45caaff12fabe543d1ee` |

The full diff against `700adc0` preserves SQLite schema 2 and
`io.github.silviobig96.devstoragemanager`. It adds only the scoped local
main command permission and leaves all existing commands and dependency
manifests intact. The new production paths use read-only metadata and
fixed recipes. No scans of personal caches or workspaces, content reads,
subprocess tool execution, production networking, telemetry, cleanup,
or Phase 04.3 work were performed. The tracked follow-ups for
Dashboard presentation, deferred VoiceOver, retired epochs and native
fixture organization remain.
