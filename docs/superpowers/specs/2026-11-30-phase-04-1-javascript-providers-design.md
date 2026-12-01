# Phase 04.1 — Provider Foundation & JavaScript Caches

**Date:** 2026-11-30. **Status:** Accepted for development on 2026-12-01.
**Base:** `4c336c0e93551db820320b159b9e3b7b21474d94` (merged Phase 03).
**Branch:** `feat/phase-04-1-javascript-providers`.

This spec details 04.1 only. The [roadmap](../../roadmap.md#phase-04--developer-storage-providers)
lists the proposed later provider groups. The [plan](../plans/2026-11-30-phase-04-1-javascript-providers.md)
tracks implementation and verification. The
[Phase 03 acceptance](../reviews/2026-10-16-phase-03-scanner-core-verification.md#human-acceptance-decision)
is for development. The three inherited P02 checks are resolved and
[P03-VOICEOVER](../reviews/2026-10-16-phase-03-scanner-core-verification.md#p03-voiceover)
stays deferred until Phase 05.

## Goal and scope

Let a macOS developer explicitly measure known npm, Yarn and pnpm cache
locations without configuring any workspace. Show tool, artifact, evidence,
local location, observed sizes, coverage, validated classification and useful
limitations. Finding a cache signature indicates storage associated with a tool.
It does not establish that a binary is installed, active, current or verified.

Workspace scans keep their configured-root scope. A separate **Developer tools
scan** starts only through explicit intent and checks a fixed set of locations.
Neither startup nor view navigation triggers discovery. Cleanup, uninstallation,
project intelligence, Git analysis, history, monitoring, Dashboard, Windows,
distribution and third-party plugins are outside 04.1.

| Approach                                              | Trade-off                                                                                                                                                   | Decision                                           |
| ----------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------- |
| Fixed defaults with bounded metadata evidence         | Works with zero workspaces and avoids parsing executable or secret-bearing inputs. Misses customized, redirected or unrecognized layouts.                   | Recommended first slice.                           |
| Ask for a custom cache folder through a native picker | Explicit user scope helps with non-default locations. Introduces persistent or one-off grants and needs equally strict artifact verification.               | Consider in a separately reviewed design.          |
| Resolve effective config or query a tool              | Better version-specific coverage. Configuration can contain tokens, interpolation and redirects. Even a query can load local code or start other processes. | Requires separate authorization and threat review. |

Reusing Phase 03's coordinator and engine preserves cancel, replay and resource
ownership. Independent per-provider walkers would make the caps and deduplication
per-provider, so the proposal uses one worker and one accounting table per scan.

## Source-backed discovery catalog

Paths below are relative to the current user's macOS account home as resolved
by the OS adapter. They are exact supported layout signatures. A version-shaped
folder name identifies a storage layout, never the installed CLI version.

| Variant ID           | Fixed measurement root         | Additional metadata evidence required                                                                                                                                                        |
| -------------------- | ------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `npm_cacache`        | `.npm/_cacache/content-v2`     | Sibling `index-v5` is a real directory. Both must satisfy the anchored root rules.                                                                                                           |
| `yarn_classic_v6`    | `Library/Caches/Yarn/v6`       | Among the first 32 direct cursor attempts, a real `npm-*` package directory has a real `node_modules` child. The `npm-` prefix alone is insufficient.                                        |
| `yarn_modern_global` | `.yarn/berry/cache`            | A direct ordinary archive with a Yarn-shaped `*-<10 hex digits>.zip` or `*-<numeric cache key>[c<level>].zip` name is observed in the first 32 cursor attempts. The archive is never opened. |
| `pnpm_store_v10`     | `Library/pnpm/store/v10/files` | Sibling `index` is a real directory.                                                                                                                                                         |
| `pnpm_store_v11`     | `Library/pnpm/store/v11/files` | Sibling `index.db` is an ordinary local, materialized regular file by metadata. Never open the database.                                                                                     |

Fixed locations plus typed structure are conservative evidence, not proof of
contents or origin. The measurement is the indicated payload subtotal within
the traversal policy. It does not establish executable installation, installed
version, recent use, package validity, regeneration or reclaimable space.
At the first level, the shared engine admits only
`npm-*` directories for Yarn Classic and matching ordinary archives for modern
Yarn. Count and label other entries as policy exclusions and never descend
into them. This excludes Classic's `.tmp` and arbitrary sibling folders.
Content within an admitted package directory, npm's `content-v2`, or pnpm's
`files` is measured as storage at the associated location. Individual files
have no inferred package ownership. An empty verified npm/pnpm payload can
report an observed zero. A present root without required evidence is
unverified with no byte estimate. Unknown layouts outside the fixed list are
outside probing scope.

- **npm:** npm documents the POSIX `~/.npm` default and opaque `_cacache`
  layout. The narrower content and index markers come from cacache v19.0.1.
  Global packages are installed under the npm prefix and excluded along with
  `_npx`, logs, config and project `node_modules`. `cache` may be overridden by
  flags, environment and npmrc. npmrc can hold registry-scoped credentials.
  [npm cache](https://docs.npmjs.com/cli/v11/commands/npm-cache/),
  [npm folders](https://docs.npmjs.com/cli/v11/configuring-npm/folders/),
  [npm config](https://docs.npmjs.com/using-npm/config/),
  [npmrc](https://docs.npmjs.com/files/npmrc/),
  [cacache format versions](https://raw.githubusercontent.com/npm/cacache/v19.0.1/package.json).
- **Yarn Classic:** v1.22.22 selects `Library/Caches/Yarn` on macOS absent
  `XDG_CACHE_HOME`, uses cache layout `v6`, and can fall back to temp or a
  configured location. Exclude fallback, alternate layouts, global installs,
  links and configured offline mirrors. This supports the tested registry
  package layout only.
  [Default locations](https://raw.githubusercontent.com/yarnpkg/yarn/v1.22.22/src/util/user-dirs.js),
  [Version constants](https://raw.githubusercontent.com/yarnpkg/yarn/v1.22.22/src/constants.js),
  [Cache root setup](https://raw.githubusercontent.com/yarnpkg/yarn/v1.22.22/src/config.js),
  [Classic cache overrides](https://classic.yarnpkg.com/en/docs/cli/cache/).
- **Modern Yarn:** Yarn 4 defaults to global caching; older versions or projects
  can use local caches. Its default global folder is `~/.yarn/berry`, and the
  checked implementation uses its `cache` child. Settings and environment
  override both. Project `.yarn/cache` can be a committed offline mirror for
  zero-installs. Exclude it, PnP files, releases, plugins, metadata, unplugged
  dependencies and the rest of the global folder.
  [Settings](https://yarnpkg.com/configuration/yarnrc/),
  [Yarn 4 default change](https://yarnpkg.com/advanced/changelog#400),
  [Archive naming and mirror implementation](https://raw.githubusercontent.com/yarnpkg/berry/%40yarnpkg/cli/4.9.2/packages/yarnpkg-core/sources/Cache.ts),
  [Zero-installs](https://yarnpkg.com/features/caching).
- **pnpm:** The macOS default store base is `~/Library/pnpm/store` absent
  overrides such as `PNPM_HOME`, `XDG_DATA_HOME` and `storeDir`. v10 separates
  `index` from `files`; v11 moved to `index.db`. Older `v3` and future layouts
  such as file-based v11 indexes require their own evidence and are outside this
  slice. Exclude per-volume stores, project-local stores, global package
  directories, package metadata cache, `links` global virtual store, index
  data and `node_modules/.pnpm`. Project copies can be hard links, clones or
  independent copies. A link outside scanned scope is possible.
  [Store and virtual-store settings](https://pnpm.io/10.x/settings#storedir),
  [v10 store change](https://github.com/pnpm/pnpm/releases/tag/v10.0.0),
  [v11 store change](https://github.com/pnpm/pnpm/releases/tag/v11.0.0),
  [Link layout](https://pnpm.io/symlinked-node-modules-structure).

No PATH probes, subprocesses, reads of package archives or config, environment
override parsing, downloads or service calls. Report that custom caches are
outside the checked scope. Never log raw errors, descendant names, config
values, package names, registry URLs, secrets or identity keys. Only the
recognized home-relative root label is sent to the UI.

## Boundaries and data flow

1. An internal registry in core defines three `ProviderId` values
   (`npm`, `yarn`, `pnpm`), category `javascript.package_storage`, supported
   platform macOS, both modes, and the five `ProviderRootId` variants above.
   A static table plus a small typed discovery seam is enough. Providers
   produce candidate observations and typed diagnostics. They own neither
   traversal, policy, IPC, database, nor an extensible module loader.
2. Application validates request and reserves the existing `ActivityGate`.
   The existing worker resolves fixed root variants with one `ScanControl`
   shared across discovery and measurement. There is no personal workspace
   lookup, global scanning fallback, or workspace-row creation for caches.
3. Native discovery extends the existing real-user account lookup to return
   the home path independent of process overrides. Reject execution when
   effective and real user differ or when either is root. Require an absolute
   home with normal components, neither filesystem root nor a mount root.
   Walk home components from the OS root using no-follow directory descriptors and never
   enumerate those parents. Do not enter a network, unsupported or cloud
   path. A supported local mount transition on the OS-provided path to home
   is permitted (including macOS System to Data). Every mount transition
   below the anchored home is excluded. Accept only directory
   components with required identity/type/local scope facts. Fixed marker
   lookups and sampled descendants use the same no-follow/mount/cloud checks
   and verify exact component spelling using native metadata. A case-insensitive
   match alone is insufficient. Keep the identities of home, fixed components
   below home, measurement root and the specific marker witness (including any
   sampled Yarn relative names) in a bounded Rust-only proof. Before
   measurement walk the same recipe, compare these identities, and look up that
   exact marker without resampling directory order. Reject drift before
   enumerating the measured root and hand off the verified descriptor to the
   shared cursor. Once anchored, the existing scanner race limitations apply.
   Home stays a discovery anchor and never becomes a measurement root.
4. Adapt the workspace-coupled `ScanFilesystem::anchor_root` and scanner
   engine to consume a validated root union (workspace record or provider
   proof). Use internal `ScanRootKey::{Workspace(WorkspaceId),
Provider(ProviderRootId)}` and compact root slots for the existing accounting
   table. Preserve numeric order for workspace IDs, fixed catalog order for
   provider IDs, and the 64-byte identity slot size. Reuse `ScanDirectory`,
   `ScanReadPolicy`, `ObjectIdentity`, scanner traversal, progress and
   accounting. A generic arbitrary-path native command or provider-specific
   walker would break this boundary.
5. The core maps one observation per variant to a validated report. Return
   the typed provider, category, artifact kind, finite evidence codes,
   home-relative location, logical bytes and observed allocation, coverage,
   proposed and validated classification, typed reason/explanation and
   diagnostics. `ScanMetrics` retains decimal-string quantities and nullable
   unavailable allocation. Raw proof, path internals and filesystem
   identities stay in Rust. No result persistence or schema change.

### Safety and overlap

Providers may propose `Review` for a recognized artifact and `Protected` for
ambiguous evidence. The core validates all 04.1 outputs as `Protected` with
policy version `javascript-cache-observation-v1`, no allowed actions and
reclaimability `Unknown`. A recognized tree can still contain offline-only,
shared or actively used data. A valid usage measurement is independent of
regeneration or deletion eligibility. Inherited protected facts are absorbing.
Any future downgrade requires a versioned core rule, focused tests and human
security review. No cleanup entry point, write, sudo, FDA or privileged helper
is introduced. No permissions change to get past denied metadata.

Within one tools scan, exact and nested aliases and hard links use the existing
native identity table and exclusive first-owner accounting. Report
`coveredByRootIds` and propagate partial coverage. A separate workspace scan can
observe the same data, independently. UI never adds the two scopes or presents
them as a combined unique disk total. A future combined mode would need one
shared identity table and explicit mixed intent. Current hard-link deduplication
does not prove exclusive physical blocks, including APFS clones. Never label an
observed allocation or sum as reclaimable.

### Outcomes and budgets

For each fixed variant, distinguish `missing`, `unverified`, `unavailable`,
`measured`, and `not_attempted`. A verified root can be measured partially
with separate coverage. A missing default does not prove a tool is uninstalled.
Missing supported paths are normal; inaccessible/ambiguous paths, changed
identities, per-root failures and cutoffs retain successful siblings and explain
scope. All defaults successfully probed and absent is a successful empty
discovery with unavailable measurement coverage, not zero bytes or scanner
failure. This outcome requires all five probes to finish and report missing.
A cutoff before the first measurement retains its incomplete or cancelled
state. Shared identities can produce zero exclusive contribution without an
empty payload. On cancellation/time limit, pending variants are `not_attempted` and
any measured prefix remains partial. Emit fixed, grouped diagnostic codes for
permission, path change, unsupported evidence/layout, bounded sample, cutoff
and cancellation. No per-entry output or arbitrary provider strings.

Keep the Phase 03 scanner limits: Quick 25,000 attempts, depth 8, 5 s and
25,000 identities / 4 MiB slots; Deep 250,000 attempts, depth 32, 120 s and
250,000 identities / 32 MiB slots. Keep 36 live descriptors, 128 diagnostic
groups, 32 KiB escaped scope, 128 KiB encoded snapshot and terminal reserve,
250 ms visible polling, one worker and no queue. Discovery is capped at five
roots, 384 issued native metadata/descriptor acquisition calls including
revalidation and at most 32 cursor attempts per Yarn variant during discovery.
Charge discovery cursor attempts including EOF/failure against the same
entry budget and start the existing time budget before discovery.
Use a constant number of probe descriptors (at most three), drop discovery
handles before the engine's stack is opened and include provider reply bytes
in exact serialization limits. RAII release still runs after cancellation.
Check control before/after each OS call. Time is a cooperative budget, not a
hard bound on an in-flight syscall. Scope failures are per root unless a
global budget/cancel is reached.

Reserve the 384 calls equally between discovery and revalidation so one
large sample cannot spend the descriptor reacquisition allowance. Count
issued OS probe calls even on error, including calls behind sampled cursor
attempts. Only issued cursor attempts contribute to the shared traversal
attempt metric, from both discovery and DFS. At a probe cap, mark an
interrupted candidate unavailable with a typed limit diagnostic and untouched
candidates not attempted. Previously verified candidates can still measure
within the revalidation allowance. Fixed order favors earlier roots at a
cutoff. Retain the exact spent-attempt total.

Reuse streaming partial results and existing limit diagnostics for large
stores. Fixed root order and existing count/identity limits may leave later
variants unmeasured; show this rather than treating them as absent. Compare
controlled synthetic fixtures below and above each mode's budgets, nested
and hard-link-heavy trees, and a barrier-blocked I/O cancellation. Record
attempts, peak descriptors, table capacity, serialized bytes and observed
fixture latency, with the same run inputs. Native filesystem fixtures can
be modest. Do not infer real store speed from them. No new scheduler,
resume, limit increases, staged parallel scans or second worker.

### IPC and UI

Add only `start_developer_tools_scan` with `{request:{requestId,expectedEpoch,mode}}`
and strict unknown-field rejection. The command represents the fixed catalog;
JavaScript cannot supply paths, providers, overrides, limits or workspace IDs.
Backend selects the provider scope from the command. Require local `main`
webview ACL and actual containing-window guard as in scans today. Check native
denial with a counted fixture implementation before production I/O wiring.

Reuse `get_workspace_scan`, `get_workspace_scan_session` and
`cancel_workspace_scan` as backwards-compatible shared session operations.
Workspace snapshot JSON stays unchanged when `developerTools` is absent.
Tools snapshots use empty `workspaces` and a present
`developerTools: {variants: ProviderResult[]}` object. Existing scan-wide
metrics, coverage, state, generation/revision and worker flags apply to the
current scope only. Keep the sealed scan-wide Phase 03 protection DTO.
Put the new validated policy version only on provider rows. Append optional
typed provider variant IDs and scope-appropriate fixed copy to grouped
diagnostics, omitted for workspace scans. Seed five stable pending rows at
start and retain them through running, cancel, panic and payload-limit fallback.
The publisher updates Running from measured provider or workspace progress.
All missing terminates Completed with coverage Unavailable and null variant
metrics. Denied or unverified-only terminates Error with typed diagnostics and
unavailable coverage. Measured plus unavailable keeps the measured prefix
and Partial coverage. Cancellation wins subject to the existing coordinator
race rules. Reserve both terminal and cancel envelope bytes for five rows.
Keep replay-before-busy behavior.
A reused request ID with a different scope conflicts; a retained same-intent
replay does not run a second discovery. Use a single App-owned controller,
one pending scoped start intent and one cancel/recovery path. Restore neither
scan intent nor results after application restart.

Add a compact **Developer tools** section in Overview with Quick and Deep
buttons scoped by a clear accessible name, and a concise list of variants and
warnings. Keep existing Workspaces controls and macOS visual conventions.
The shared live worker disables other starts and workspace writes while
availability and cancel continue to work. Read out terminal status and
meaningful transitions, never announce each counter sample. Use existing
semantic tokens and primitives. Render status distinctly for “No supported
cache found”, “Location found; measurement unavailable”, partial, cancelled,
and complete within the declared scope. Show coverage per metric, exact
observed sizes, classified reason and scope exclusions. Name the concrete
payload measured and explain that custom, redirected and other layouts are
outside the checked scope. No combined score,
chart, fake data, new route or action for reclaiming space.

## Review decisions and acceptance

The implementation authorization approves the five fixed layouts and their
conservative evidence, explicit separate scope with no combined total,
all-`Protected` policy for 04.1 and one new local-main IPC start.
Config parsing, native picker expansion, tool
queries, wider discovery and additional eligibility would need separate review.

The plan uses independent npm/Yarn/pnpm fixtures without installing a tool or
scanning a personal home. Test absent/unsupported results, hostile-looking
paths and contents, inaccessible roots, partial failures, symlinks and
replacement, deduplication, shutdown/cancel/replay, fixed budgets and zero
content/exec/write/network operations. Reuse Phase 03's opt-in native target
and production registrations. Require functional and fresh native QA plus
explicit human visual QA before accepting the new UI. Preserve the Phase 05
VoiceOver obligation. The [verification record](../reviews/2026-12-01-phase-04-1-javascript-providers-verification.md)
tracks tested source and current gates.

On 2026-12-01, the human explicitly approved the interface after trying Quick
and Deep with real caches. Functional and native QA pass within the scope
documented in the verification record. Human visual QA passes by explicit
approval. Acceptance covers development, with release acceptance ungranted.
The [decision and voluntary observations](../reviews/2026-12-01-phase-04-1-javascript-providers-verification.md#human-acceptance-decision)
track follow-ups for Phase 04.2 and Phase 05.
