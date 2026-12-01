import { vi } from 'vitest';
import type {
  ProviderResult,
  RuntimeLocation,
  RuntimeVersionResult,
  ScanMetrics,
  ScanMode,
  ScanSnapshot,
} from '../../lib/scans';
import type { WorkspaceScanController } from './useWorkspaceScan';

export function scanMetrics(overrides: Partial<ScanMetrics> = {}): ScanMetrics {
  return {
    observedLogicalBytes: '1073741824',
    observedAllocatedBytes: '4096',
    uniqueFiles: '1',
    uniqueDirectories: '1',
    referencesDeduplicated: '0',
    allocationMeasuredFiles: '1',
    allocationUnknownFiles: '0',
    policyExcludedEntries: '0',
    unmeasuredEntriesLowerBound: '0',
    unmeasuredBytes: null,
    logicalCoverage: 'complete_within_policy',
    allocatedCoverage: 'complete_within_policy',
    ...overrides,
  };
}
export function scanSnapshot(
  overrides: Partial<ScanSnapshot> = {},
): ScanSnapshot {
  return {
    sessionId: 's:p1-t1-g1:1',
    requestId: '01234567-89ab-cdef-0123-456789abcdef',
    epoch: 'p1-t1-g1',
    mode: 'quick',
    state: 'completed',
    revision: '1',
    startedAt: '1',
    finishedAt: '2',
    workerActive: false,
    stopReason: null,
    failure: null,
    entryAttempts: '1234',
    metrics: scanMetrics(),
    coverage: 'complete_within_policy',
    workspaces: [
      {
        workspaceId: '1',
        displayName: 'Code',
        selectedPath: '/fixture/one/Code',
        state: 'completed',
        metrics: scanMetrics(),
        coverage: 'complete_within_policy',
        coveredByWorkspaceIds: [],
      },
    ],
    protection: {
      safetyLevel: 'protected',
      policyVersion: 'scanner-measurement-v1',
      allowedActions: [],
      reclaimability: 'unknown',
    },
    diagnostics: [],
    ...overrides,
  };
}
type TestScanController = Omit<
  WorkspaceScanController,
  'start' | 'cancel' | 'reconnect'
> & {
  start: (ids: string[], mode: ScanMode) => Promise<void>;
  cancel: () => Promise<void>;
  reconnect: () => Promise<void>;
};
export function scanController(
  overrides: Partial<WorkspaceScanController> = {},
): TestScanController {
  return {
    status: 'ready',
    snapshot: null,
    error: null,
    pendingStart: null,
    start: vi.fn().mockResolvedValue(undefined),
    startDeveloperTools: vi.fn().mockResolvedValue(undefined),
    cancel: vi.fn().mockResolvedValue(undefined),
    reconnect: vi.fn().mockResolvedValue(undefined),
    ...overrides,
  };
}

export const providerVariants = [
  ['npm_cacache', '~/.npm/_cacache/content-v2'],
  ['yarn_classic_v6', '~/Library/Caches/Yarn/v6'],
  ['yarn_modern_global', '~/.yarn/berry/cache'],
  ['pnpm_store_v10', '~/Library/pnpm/store/v10/files'],
  ['pnpm_store_v11', '~/Library/pnpm/store/v11/files'],
] as const;

export function providerRow(
  index: number,
  overrides: Partial<ProviderResult> = {},
): ProviderResult {
  const [rootId, locationLabel] = providerVariants[index]!;
  return {
    rootId,
    locationLabel,
    providerId: index === 0 ? 'npm' : index < 3 ? 'yarn' : 'pnpm',
    artifactKind: index < 3 ? 'package_cache' : 'package_store',
    category: 'javascript.package_storage',
    evidence: [],
    metrics: null,
    coverage: 'unavailable',
    proposedProtection: 'protected',
    validatedProtection: {
      safetyLevel: 'protected',
      policyVersion: 'javascript-cache-observation-v1',
      allowedActions: [],
      reclaimability: 'unknown',
    },
    outcome: 'missing',
    explanation: 'default_location_missing',
    coveredByRootIds: [],
    ...overrides,
  };
}

export function runtimeSnapshot(): ScanSnapshot {
  const observed = scanMetrics({
    observedLogicalBytes: '0',
    observedAllocatedBytes: null,
    allocationMeasuredFiles: '0',
    allocationUnknownFiles: '1',
    allocatedCoverage: 'unavailable',
  });
  const version: RuntimeVersionResult = {
    manager: 'fnm',
    layout: 'fnm_xdg_default',
    version: '20.1.0',
    artifact: 'node_runtime_directory',
    evidence: 'executable_node_marker',
    outcome: 'measured',
    metrics: observed,
    coverage: 'partial',
    coveredBy: [],
    validatedProtection: {
      safetyLevel: 'protected',
      policyVersion: 'node-runtime-observation-v1',
      allowedActions: [],
      reclaimability: 'unknown',
    },
  };
  const layouts: RuntimeLocation['layout'][] = [
    'nvm_default',
    'fnm_xdg_default',
    'fnm_legacy_home',
    'fnm_apple_data',
    'volta_default',
  ];
  const locations: RuntimeLocation[] = layouts.map((layout) => ({
    layout,
    outcome: 'checked',
    policyExcludedEntries: '0',
    unverifiedCandidates: '0',
    unavailableCandidates: '0',
    cappedCandidates: '0',
  }));
  const total = {
    ...observed,
    uniqueDirectories: '2',
    referencesDeduplicated: '1',
  };
  return scanSnapshot({
    workspaces: [],
    metrics: total,
    state: 'partial',
    coverage: 'partial',
    diagnostics: [
      {
        runtime: {
          manager: 'fnm',
          layout: 'fnm_xdg_default',
          version: '20.1.0',
        },
        workspaceId: null,
        code: 'runtime_parent_changed',
        severity: 'warning',
        message: 'Fixture diagnostic.',
        count: '1',
      },
    ],
    nodeRuntimes: {
      managers: [
        {
          manager: 'nvm',
          versions: [],
          locations: locations.slice(0, 1),
          metrics: null,
          coverage: 'unavailable',
        },
        {
          manager: 'fnm',
          versions: [
            version,
            {
              ...version,
              layout: 'fnm_legacy_home',
              metrics: {
                ...observed,
                uniqueFiles: '0',
                allocationUnknownFiles: '0',
                referencesDeduplicated: '1',
              },
              coveredBy: [
                {
                  manager: 'fnm',
                  layout: 'fnm_xdg_default',
                  version: '20.1.0',
                },
              ],
            },
          ],
          locations: locations.slice(1, 4),
          metrics: total,
          coverage: 'partial',
        },
        {
          manager: 'volta',
          versions: [],
          locations: locations.slice(4),
          metrics: null,
          coverage: 'unavailable',
        },
      ],
    },
  });
}
