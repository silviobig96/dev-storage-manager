# Phase 04.2 — Node Runtimes & Scoped Provider Scans

- **Date** — 2026-12-01
- **Status** — Approved for implementation
- **Platform** — macOS
- **Base** — `700adc018c975db122b29c11d2b1e224dca9a1b9`
- **Implementation** — [Phase 04.2 plan](../plans/2026-12-01-phase-04-2-node-runtimes.md)

## Goal and decision boundary

Measure recognized Node.js runtime directories associated with NVM, fnm and
Volta. Show the manager, location, inferred version, artifact type, evidence,
logical bytes, observed allocation, coverage and diagnostics. A runtime image
may have been fetched or prepared without ever being selected. The result
attests to a compatible layout and metadata observed during this session.

Established constraints are read-only metadata access, explicit starts,
one active session and worker, one shared scanner, no cleanup authority,
and preservation of Workspaces, the five JavaScript cache variants, SQLite
schema 2 and the bundle identifier. The human approved the layouts, limits,
IPC evolution and minimal Overview presentation for this phase.

[Phase 04.1's voluntary observations](../reviews/2026-12-01-phase-04-1-javascript-providers-verification.md#voluntary-human-scan-observations)
show that Quick exhausted 25,000 attempts while measuring npm and left pnpm
unmeasured. Deep used 240,486 of 250,000 attempts (~96.2%), measured 217,945
files and observed 10,396,774,400 allocated bytes. The voluntary run has no
elapsed-time measurement or independent filesystem verification.
Separate groups address budget competition without raising entry limits.

## Group strategy and compatibility

| Alternative                          | Effect                                                                                                                                         | Decision                                                                  |
| ------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------- |
| A. Typed group on an explicit start  | One closed contract and one coordinator. Each start has a group-specific catalog and its own bounded session.                                  | **Proposed.** Extend the contract additively with one scoped entry point. |
| B. One command per group             | Straightforward for two groups, with another registration, ACL and handler for every added group.                                              | Keep the legacy command as a compatibility wrapper.                       |
| C. General scan with divided budgets | Requires group scheduling, starvation policy and a new combined result contract. Reduces the budget for work users explicitly want to measure. | Defer combined scans.                                                     |

Add `start_provider_scan({request: {requestId, expectedEpoch, mode, group}})`.
The closed wire enum is `javascript_caches | node_runtimes`. Use the existing
opaque request ID and epoch types and `quick | deep` mode. Reject omitted or
unknown group values, null, raw bodies, extra keys at either level and
malformed IDs, epochs or modes. Payloads contain no paths, provider lists,
limits or dynamic configuration. `/`, HOME overrides and arbitrary native
paths are outside the callable interface.

Keep `start_developer_tools_scan` exactly as in 04.1, with its strict legacy
three-field request. Normalize it to the same `JavaScriptCaches` intent as the
new command before replay matching. A matching retained request returns the
same session even while the worker holds the gate or the original epoch has
advanced. Reused IDs with a different mode, group or workspace intent conflict.
Distinct requests keep the existing epoch and busy rules. In-flight uncertainty
retains its original intent and epoch, including the group, across recovery
and retry. Status and cancel continue through `get_workspace_scan`,
`get_workspace_scan_session` and `cancel_workspace_scan`.

The existing workspace and JavaScript cache snapshots retain their current
shape, diagnostics, cache variant ordinals and outcomes. A Node session returns
`nodeRuntimes` on the shared snapshot from the first publication (including
start/recovery) and has an empty `workspaces` array and no `developerTools`
field. In-process scope is a closed intent/result discriminator, with exactly
one projection per snapshot. `developerTools` alone continues to identify a
cache snapshot. A consumer of shared status must recognize the new Node
discriminator to interpret that scope. The bundled frontend and backend ship
together. A legacy caller still starts, polls and cancels its own cache
session under the old contract. No parallel per-group worker, retained result
store or cumulative total across sessions is introduced.

## Source-backed macOS catalog

Paths below are relative to the real account's home. `<v>` requires `v` plus
the canonical numeric triple. `<version>` is the bare triple. The
measured root is the final directory in the second column. Each requires the
additional `bin/node` marker beneath that root. The fixed layout key is part
of provenance and determines the displayed location label.

| Manager / layout key    | Runtime root                                                       | Source coverage                                                 |
| ----------------------- | ------------------------------------------------------------------ | --------------------------------------------------------------- |
| NVM / `nvm_default`     | `~/.nvm/versions/node/<v>`                                         | Modern NVM `versions/node` layout.                              |
| fnm / `fnm_xdg_default` | `~/.local/share/fnm/node-versions/<v>/installation`                | fnm XDG fallback data directory without a custom override.      |
| fnm / `fnm_legacy_home` | `~/.fnm/node-versions/<v>/installation`                            | fnm's explicit legacy home fallback.                            |
| fnm / `fnm_apple_data`  | `~/Library/Application Support/fnm/node-versions/<v>/installation` | macOS installer location and Apple data fallback in fnm source. |
| Volta / `volta_default` | `~/.volta/tools/image/node/<version>`                              | Unix home and Node image locations in Volta's v4 layout.        |

- **NVM.** Modern versions live under `versions/node`, with the version's
  `bin` and `include` inside that directory. Old layouts use `$NVM_DIR/v…`
  directly, and io.js has a different tree. `NVM_DIR` or `XDG_CONFIG_HOME`
  can change the base. Exclude `.cache/bin`, `.cache/src`, `alias`, `current`,
  the legacy layouts and shell configuration. ARM64 and Intel builds can use
  the same version location. [NVM README](https://github.com/nvm-sh/nvm/blob/v0.40.8/README.md),
  [installer](https://github.com/nvm-sh/nvm/blob/v0.40.8/install.sh),
  [runtime layout, cache and aliases](https://github.com/nvm-sh/nvm/blob/v0.40.8/nvm.sh).
- **fnm.** `directories.rs` tries the XDG data location, `.fnm`, then Apple
  data on macOS when earlier locations are absent. This phase checks all three
  fixed paths independently, without inferring which one fnm chooses. `FNM_DIR`,
  `--fnm-dir` and custom `XDG_DATA_HOME` can change the location. The downloader
  stages under `node-versions/.downloads` and installs into `<v>/installation`.
  Do not probe staging, `aliases` (including `default`), multishell links or
  config. fnm can choose a distribution architecture separately from the
  version name. [fnm README](https://github.com/Schniz/fnm/blob/v1.38.1/README.md),
  [XDG default data directory](https://specifications.freedesktop.org/basedir-spec/latest/),
  [directory strategy](https://github.com/Schniz/fnm/blob/v1.38.1/src/directories.rs),
  [configuration](https://github.com/Schniz/fnm/blob/v1.38.1/src/config.rs),
  [download and Unix install layout](https://github.com/Schniz/fnm/blob/v1.38.1/src/downloader.rs),
  [Apple Silicon selection](https://github.com/Schniz/fnm/blob/v1.38.1/src/commands/install.rs).
- **Volta.** Use the Unix `.volta` default and ignore `VOLTA_HOME` overrides.
  Volta unpacks the Node distribution into `tools/image/node/<version>` and
  stores download inventory separately under `tools/inventory/node`. Exclude
  `cache/node`, the inventory, `tools/image/packages`, other tool images,
  `tools/user` default-toolchain data, `bin` shims, `hooks.json`, project pins
  and other configuration. Archive architecture selection does not add a
  supported version-directory suffix. [Volta Unix setup](https://docs.volta.sh/guide/getting-started),
  [Unix home](https://github.com/volta-cli/volta/blob/v2.0.2/crates/volta-core/src/layout/unix.rs),
  [v4 layout](https://github.com/volta-cli/volta/blob/v2.0.2/crates/volta-layout/src/v4.rs),
  [download and image extraction](https://github.com/volta-cli/volta/blob/v2.0.2/crates/volta-core/src/tool/node/fetch.rs),
  [distribution selection](https://github.com/volta-cli/volta/blob/v2.0.2/crates/volta-core/src/tool/node/mod.rs).

Accept exactly three ASCII decimal components parsed into `u32`. Reject
leading zeros except the single digit `0`, signs, whitespace, prereleases,
build suffixes, aliases, architecture suffixes and malformed UTF-8. The
typed parser returns a numeric triple only. The app never uses a free-form
filesystem entry as a proof or IPC key. CPU architecture, executable contents,
integrity, launchability and active/default status remain unknown.

The artifact is a **Node runtime directory** and its eligible descendants.
Regular files within that boundary may include bundled tools, headers,
documentation or per-version global packages such as those placed under
`lib/node_modules`. Scope includes their observed contribution to the runtime
directory, with no separate package inventory or Node binary-only subtotal.
Symlinked packages are excluded. Standalone global prefixes, Volta package
images, downloads, aliases, shims and configurations outside the artifact
have no measured rows. Metadata from an in-scope ordinary file does not
identify its contents or package ownership.

## Discovery, proof and revalidation

1. Use the existing macOS provider home and descriptor boundary. Resolve the
   account via `getuid`, `geteuid`, `getpwuid_r`. Reject root or mismatched UIDs.
   Never consult HOME, tool env variables, process PATH or profile files.
   Retain the Phase 04.1 policy on allowed ancestry mount transitions and
   cloud metadata. This group supports up to eight account-home components.
   Classify longer ancestry as unsupported. Preserve validation of literal
   components, actual spelling, local filesystem capability, persistent
   volume identity and materialized scope. Never enumerate the home or its
   parents as a fallback.
2. Open each fixed version-parent path with descriptor-relative, no-follow
   metadata checks. The parent is discovery-only. The only discovery name
   stream is the direct-child cursor of that parent. Check identity before
   opening a readable descriptor. Bind the listing to the parent identity
   and full-precision mtime/ctime captured before the first read. Compare
   the fingerprint after the last read, when reopening for candidate proof,
   and during root revalidation. If drift is detected during discovery,
   discard that layout's candidates and already selected proofs, report
   the location unavailable with a changed diagnostic, and continue within
   the original limits. During measurement, preserve earlier observations,
   leave unresolved roots from that layout unavailable and qualify coverage.
   Changes outside these observable facts are subject to Phase 03's
   non-atomic observation limits.
3. Visit layouts in catalog order, consuming their native directory order
   up to the name limit. Ignore dot entries and unsupported name shapes
   without inspecting descendants. Count policy exclusions without recording
   arbitrary names. Sort collected canonical candidates by numeric version
   descending per manager, breaking ties by fixed layout order. Probe at most
   64 candidates, taking one candidate from each nonexhausted manager per
   round (NVM, fnm, Volta). Cap verified selections at 24 per manager and 32
   across the scan. Skip further candidates for a manager at its cap. Record
   observed-but-unchecked candidates as capped counts and mark incomplete
   discovery. When enumeration ends at a limit without EOF, the number and
   versions of unseen entries stay unknown. Sorting applies to the collected
   candidates only. Results do not imply the latest 32 installed versions.
4. Before admitting a root require exact spellings, real directory types,
   same approved volume and local materialization for every recipe component,
   including `bin`. Require `bin/node` to be a materialized, ordinary file
   on the same mount, with at least one execute mode bit. Request permissions
   together with type, name, mount, cloud and identity in the no-follow native
   metadata observation. A missing attribute fails closed. An execute bit is
   a structural marker, with no file open or content check. Store home ID,
   component identities and marker ID/mode bits in a bounded, Rust-only proof.
   No aliases or symlinks are followed. [Darwin attribute contract](https://github.com/apple-oss-distributions/xnu/blob/main/bsd/man/man2/getattrlist.2).
5. Drop discovery cursors before measurement. On each anchor, re-resolve the
   account home and reopen the exact chain, match the proof and marker, and
   verify the readable root descriptor with the existing scanner machinery.
   A disappearance, substituted object, changed marker or unsupported
   permission fails that root with a scoped diagnostic. The existing walker
   enforces no-follow descendants, no unsupported mount crossings, local
   cloud policy and metadata-only eligibility. Aliases, symlinks, cloud flags
   and special files never expand authority. No extra discovery pass or
   retries on replacement. The walk is bounded, read-only, and non-atomic.

## Accounting and coverage

Add a typed runtime `ScanRootKey` variant keyed by fixed layout and numeric
version, and a runtime `ScanRoot` proof variant. Manager is derived from the
layout. Two fnm locations with the same version are separate observed roots
with separate location labels. Only selected, proven version roots consume
`RootSlot`s. Discovery parents, managers and components are never counted
as additional roots. Reuse the existing 32-slot / `u32` dependency masks and
one 64-byte-per-slot identity table. Existing cache ordinals and workspace
keys keep their ordering and behavior. Use a fixed runtime key order (manager,
layout, numeric version descending) for the engine's first-owner accounting.
Require homogeneous root batches. Reject mixed workspace, cache and runtime
root variants before any filesystem call. Select the revalidation profile
once from the typed Rust root kind for the current batch, and pass one
mutable shared allowance to each provider anchor. Workspace anchors remain
independent of the provider allowance.

The shared engine credits each observed identity to one root. Reuse its
per-root metrics and attribution references and preserve partially covered
owners through dependency propagation. Validate runtime findings against the
closed layout/marker contract and seal a versioned `Protected` decision
with `Unknown` reclaimability and empty actions. A label, old version, large
size, missing alias or suspected inactivity has no removal semantics.

Fold each manager's exclusive version contributions with checked arithmetic
and use the engine total for the group. References and presentation order
cannot change attribution. A fully accounted shared version can contribute
zero and show “Counted under …” with the owning version/location. An empty
measured root can display an observed zero by itself. An unmeasured row has
null metrics. Allocation is separately nullable and has its own coverage.
A deduplicated contribution must preserve known and unknown allocation.
Do not manufacture subtree totals or add manager totals to their child rows.
Overflow follows the existing terminal partial/error contract and cannot
publish a complete aggregate. Totals from separate scan sessions are never
added together, including Workspaces vs either tool group.

The Node projection has exactly three manager summaries, five fixed location
outcomes and a total of at most 32 verified version rows. Version rows have
`manager`, `layout`, `version`, `artifact`, `evidence`, `outcome`, nullable
`metrics`, `coverage`, `coveredBy` and validated policy fields. Manager
summaries hold `locations`, `versions`, nullable aggregate `metrics` and
coverage. `version` and `coveredBy` derive
only from layout keys and typed triples. Diagnostic DTOs use stable codes,
counts and bounded manager/layout/version keys with no filenames, raw OS paths
or OS error strings. Use fixed account-relative location labels in the UI.

- Location outcomes distinguish `missing` (native absence), `checked` (EOF of
  the supported parent and all admissible collected names resolved),
  `unverified` (plausible entries missing required evidence), `unavailable`
  (denied, changed or unsupported), `limited` and `not_attempted`. A checked
  parent can contain zero compatible names or only out-of-policy entries.
  Keep separate counts for limited and unverified candidates when both apply.
- Version rows with attempted measurement distinguish `measured` and
  `unavailable`. Verified rows waiting behind another root are `not_attempted`
  until measured. Partial/cancelled rows with observations retain metrics and
  their actual coverage. Candidate names seen without a proven root contribute
  scoped diagnostic counts, never a version finding or a zero-byte measurement.
- A normal empty result requires all five locations to be missing or checked
  empty and no unresolved admissible candidate. Display “No supported Node
  runtime locations with verified versions found” on that successful empty
  result. Empty discovery leaves all manager metrics null and the shared
  snapshot's default totals unobserved. Suppress numeric totals for it in the
  UI. A limited location may also have denied or unverified counts.
  Preserve both and surface the budget gap first. A budget gap produces
  `partial` even if no root was measured. If no root was measured and there
  is an unavailable or unverified location without a budget gap, report
  `error` with unavailable coverage. With observed roots, any unresolved
  location or root qualifies coverage as partial. Explicit cancel and
  internal failures keep their existing terminal precedence. Identify
  policy-excluded entries separately. A logical result complete within
  policy with unknown allocation says so explicitly.
- Discovery is fair by selection, and traversal still has one global DFS
  order. If a manager uses the remaining entry or time budget, later verified
  roots keep `not_attempted`, even if their discovery was complete. Show the
  specific limiting reason and unavailable measurements by manager. Do not
  fall back to another worker, reset a budget or silently sample a different
  group. A cancelled or time-limited live worker retains the gate until exit.

## Bounded work proposals

| Resource                                   |                    Quick |                     Deep | Notes                                                                        |
| ------------------------------------------ | -----------------------: | -----------------------: | ---------------------------------------------------------------------------- |
| Entry attempts                             |                   25,000 |                  250,000 | One scope-wide pool including discovery cursor attempts, EOF and errors.     |
| Child depth                                |                        8 |                       32 | Existing per-root walker constraint.                                         |
| Cooperative time                           |                      5 s |                    120 s | Shared monotonic clock from session start. A blocked syscall may outlast it. |
| Identity records / table                   |           25,000 / 4 MiB |         250,000 / 32 MiB | 64-byte slots with the existing allocation and hard-link rules.              |
| Selected roots / descriptor bytes          |              32 / 32 KiB |              32 / 32 KiB | At most 24 verified roots per manager.                                       |
| Live descriptors / diagnostic groups       |                 36 / 128 |                 36 / 128 | One global ceiling with the existing terminal diagnostic reserve.            |
| Snapshot / visible polling interval        |         128 KiB / 250 ms |         128 KiB / 250 ms | Count actual escaped serialization and keep the terminal reserve.            |
| Node parent name / proof attempts          | 64 per layout / 64 total | 64 per layout / 64 total | At most 320 collected typed candidates before selection.                     |
| Node issued discovery / revalidation calls |            1,536 / 2,048 |            1,536 / 2,048 | Separate group-wide metadata ceilings.                                       |

For Node discovery, allow one home anchor and keep only a bounded number of
descriptors: home, one active version-parent chain with adjacent metadata
descriptors during descent, and one name cursor. Count raw `readdir` calls
for dot entries against native calls. Charge one shared entry attempt per
logical `next_name` invocation, including one that returns EOF or fails.
Reopening a layout for a marker probe must match its captured parent/chain
proof. Count every issued native probe or acquisition, including failures,
before it executes. Ordinary fd release is unconditional and does not acquire
fresh traversal authority. Each phase shares the session time/cancel control.

Validate the proposed Node allowances with native measurements before
connecting the runner. A home anchor costs at most 39 calls
(three credential/account calls, four at `/`, and eight path components at
up to four each). A same-mount version-parent prefix costs at most eight
(four named components, open plus attributes each). Budget up to 72 calls
per layout for readable cursor setup, identity/change guards and 64 logical
name calls plus dot entries. One candidate check costs up to 16 for the
reopened prefix, parent fingerprint, up to three directory opens with
attributes and one marker. Up to 45 calls cover one final fingerprint
recheck for each listed parent. The sizing sum is `39 + 5 × (8 + 72) +
64 × 16 + 45 = 1,508`. Revalidation repeats the 39-call home anchor, up to 16 calls for
prefix/fingerprint/marker, and allows seven calls for the readable root and
checked cursor, or `32 × 62 = 1,984`.
The chosen ceilings leave small margins for the exact safe composition. Do
not guarantee termination times, spend revalidation reserve in discovery, or
apply these ceilings to JavaScript caches (still 192/192). The implementation
must meter both and report cutoffs honestly. An over-budget representative
21-version or 32-root fixture requires review of the evidence and the design.

## Authority, UI and acceptance

Grant only the new command to the existing local `main` webview capability,
with the containing-window guard used by existing scan commands. Keep all
legacy handlers and grants. Before wiring either group to real discovery
through the new entry point, prove strict
validation and scope/epoch replay against a synthetic runner and denial in
MockRuntime and actual WKWebView for the new command and inherited matrix.
The legacy start keeps its existing cache runner during this checkpoint.
The existing opt-in native harness supplies isolated controlled fixtures.
Production receives neither fixtures nor new diagnostic entry points. A
missing bridge, timeout or navigation error does not prove command denial.

Overview adds an accessible two-value scan group control, defaults to
“JavaScript Caches” and leaves the current Quick, Deep and Cancel model in
place. A group selection never starts a scan. Pending starts and live work
lock group changes and keep Cancel bound to the actual active session.
When recovering, visibly identify the session's actual scope. Show a
retained result only under its own group. Selection changes never relabel
previous data. Start either group with zero workspaces. Keep Workspaces
navigation, health, listing and permitted read-only checks responsive, with
configuration frozen while the worker is live as in 04.1. Existing workspace
overlap behavior remains unchanged.

Use Overview's existing compact controls, headings and rows for group,
manager, observed total, version, location, evidence and coverage. Describe
the fixed-location exclusions and the Deep limits, and label coverage with
text independently of color. Preserve keyboard/focus behavior, concise state
announcements, normal and 200% native zoom, long-path wrapping and light/dark
at 760 × 520, 1100 × 720 and wide geometry. Leave charts, richer breakdowns,
iconography and expandable technical details for
[P05-DASHBOARD-PRESENTATION](../reviews/2026-12-01-phase-04-1-javascript-providers-verification.md#p05-dashboard-presentation).

No content reads, shell or tool invocation, environment discovery, auto scan,
cleanup or uninstallation, writes in observed folders, extra filesystem
permissions, FDA, helpers, networking, telemetry or new persisted state.
Use controlled fixture homes exclusively, with no production home override.
Proposed new authority is limited to automatic resolution of these fixed
paths after the explicit Node Runtimes start, followed by the bounds above.

The implementation checkpoint must measure 21 valid NVM versions, 32
distributed roots with all three fnm layouts, the deepest supported temporary
home, rejected candidates ahead of valid ones, and exact budget boundaries.
The estimated calls above guide composition. Fixture receipts determine
whether the implementation fits the approved limits. Functional QA and fresh
human visual QA are required. Keep [P03-VOICEOVER](../reviews/2026-10-16-phase-03-scanner-core-verification.md#p03-voiceover)
for Phase 05. Preserve stale-response protection and bound `retiredEpochs`
before Phase 09. Native fixture reorganization remains maintenance.
