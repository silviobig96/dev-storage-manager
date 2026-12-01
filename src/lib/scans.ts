import { invoke } from '@tauri-apps/api/core';

export type ScanInvoke = <T>(
  command: string,
  args?: Record<string, unknown>,
) => Promise<T>;
/** Native quantities remain canonical decimal strings throughout transport. */
export type DecimalQuantity = string;
export type ScanMode = 'quick' | 'deep';
export type ScanState =
  | 'validating'
  | 'running'
  | 'stopping'
  | 'cancelling'
  | 'completed'
  | 'partial'
  | 'cancelled'
  | 'error';
export type Coverage = 'complete_within_policy' | 'partial' | 'unavailable';
export type StopReason =
  | 'time_budget'
  | 'entry_limit'
  | 'identity_limit'
  | 'descriptor_limit'
  | 'diagnostic_limit'
  | 'result_limit'
  | 'quantity_overflow'
  | 'cancelled';
export type ScanDiagnosticCode =
  | StopReason
  | 'root_missing'
  | 'root_denied'
  | 'root_changed'
  | 'root_too_broad'
  | 'unsupported_filesystem'
  | 'changed_during_scan'
  | 'entry_missing'
  | 'entry_denied'
  | 'symlink_excluded'
  | 'mount_excluded'
  | 'special_excluded'
  | 'cloud_not_materialized'
  | 'cloud_scope_unsupported'
  | 'outside_read_scope'
  | 'unrepresentable_name'
  | 'allocation_unknown'
  | 'depth_limit'
  | 'provider_evidence_missing'
  | 'provider_entry_excluded'
  | 'provider_probe_limit'
  | 'provider_sample_limit'
  | 'runtime_name_limit'
  | 'runtime_candidate_limit'
  | 'runtime_parent_changed';
export interface ScanRequest {
  requestId: string;
  expectedEpoch: string;
  workspaceIds: string[];
  mode: ScanMode;
}
export type ProviderGroup = 'javascript_caches' | 'node_runtimes';
export type ProviderScanRequest = Omit<ScanRequest, 'workspaceIds'> & {
  group: ProviderGroup;
};
export type RuntimeManager = 'nvm' | 'fnm' | 'volta';
export type RuntimeLayout =
  | 'nvm_default'
  | 'fnm_xdg_default'
  | 'fnm_legacy_home'
  | 'fnm_apple_data'
  | 'volta_default';
export interface RuntimeVersionKey {
  manager: RuntimeManager;
  layout: RuntimeLayout;
  version: string;
}
export interface RuntimeVersionResult extends RuntimeVersionKey {
  artifact: 'node_runtime_directory';
  evidence: 'executable_node_marker';
  outcome: 'measured' | 'unavailable' | 'not_attempted';
  metrics: ScanMetrics | null;
  coverage: Coverage;
  coveredBy: RuntimeVersionKey[];
  validatedProtection: {
    safetyLevel: 'protected';
    policyVersion: 'node-runtime-observation-v1';
    allowedActions: readonly [];
    reclaimability: 'unknown';
  };
}
export interface RuntimeLocation {
  layout: RuntimeLayout;
  outcome:
    | 'checked'
    | 'missing'
    | 'unverified'
    | 'unavailable'
    | 'limited'
    | 'not_attempted';
  policyExcludedEntries: DecimalQuantity;
  unverifiedCandidates: DecimalQuantity;
  unavailableCandidates: DecimalQuantity;
  cappedCandidates: DecimalQuantity;
}
export interface RuntimeManagerResult {
  manager: RuntimeManager;
  locations: RuntimeLocation[];
  versions: RuntimeVersionResult[];
  metrics: ScanMetrics | null;
  coverage: Coverage;
}
export type ProviderRootId =
  | 'npm_cacache'
  | 'yarn_classic_v6'
  | 'yarn_modern_global'
  | 'pnpm_store_v10'
  | 'pnpm_store_v11';
export interface ProviderResult {
  rootId: ProviderRootId;
  providerId: 'npm' | 'yarn' | 'pnpm';
  artifactKind: 'package_cache' | 'package_store';
  category: 'javascript.package_storage';
  locationLabel: string;
  outcome:
    'missing' | 'unverified' | 'unavailable' | 'measured' | 'not_attempted';
  evidence: (
    | 'npm_index_v5'
    | 'yarn_classic_package'
    | 'yarn_modern_archive'
    | 'pnpm_index_directory'
    | 'pnpm_index_database'
  )[];
  metrics: ScanMetrics | null;
  coverage: Coverage;
  proposedProtection: 'review' | 'protected';
  validatedProtection: {
    safetyLevel: 'protected';
    policyVersion: 'javascript-cache-observation-v1';
    allowedActions: [];
    reclaimability: 'unknown';
  };
  explanation:
    | 'default_location_missing'
    | 'unsupported_evidence'
    | 'measurement_unavailable'
    | 'recognized_protected_cache'
    | 'not_attempted'
    | 'invalid_measurement';
  coveredByRootIds: ProviderRootId[];
}
export interface ScanStatus {
  epoch: string;
  session: ScanSnapshot | null;
}
export interface ScanMetrics {
  observedLogicalBytes: DecimalQuantity;
  observedAllocatedBytes: DecimalQuantity | null;
  uniqueFiles: DecimalQuantity;
  uniqueDirectories: DecimalQuantity;
  referencesDeduplicated: DecimalQuantity;
  allocationMeasuredFiles: DecimalQuantity;
  allocationUnknownFiles: DecimalQuantity;
  policyExcludedEntries: DecimalQuantity;
  unmeasuredEntriesLowerBound: DecimalQuantity;
  unmeasuredBytes: DecimalQuantity | null;
  logicalCoverage: Coverage;
  allocatedCoverage: Coverage;
}
export interface WorkspaceScanResult {
  workspaceId: string;
  displayName: string;
  selectedPath: string;
  state:
    | 'pending'
    | 'validating'
    | 'running'
    | 'completed'
    | 'partial'
    | 'unavailable'
    | 'cancelled';
  metrics: ScanMetrics | null;
  coverage: Coverage;
  coveredByWorkspaceIds: string[];
}
export interface ScanDiagnostic {
  runtime?: Omit<RuntimeVersionKey, 'version'> & { version?: string };
  providerRootId?: ProviderRootId;
  workspaceId: string | null;
  code: ScanDiagnosticCode;
  severity: 'info' | 'warning' | 'error';
  count: DecimalQuantity;
  message: string;
}
export interface ScanSnapshot {
  sessionId: string;
  requestId: string;
  epoch: string;
  mode: ScanMode;
  state: ScanState;
  revision: DecimalQuantity;
  startedAt: DecimalQuantity;
  finishedAt: DecimalQuantity | null;
  workerActive: boolean;
  stopReason: StopReason | null;
  failure: ScanFailure | null;
  entryAttempts: DecimalQuantity;
  workspaces: WorkspaceScanResult[];
  developerTools?: { variants: ProviderResult[] };
  nodeRuntimes?: { managers: RuntimeManagerResult[] };
  metrics: ScanMetrics;
  coverage: Coverage;
  protection: {
    safetyLevel: 'protected';
    policyVersion: 'scanner-measurement-v1';
    allowedActions: [];
    reclaimability: 'unknown';
  };
  diagnostics: ScanDiagnostic[];
}
/** The two native payload fields discriminate the scope on the shared status wire. */
export function snapshotScope(snapshot: ScanSnapshot) {
  if (
    (snapshot.nodeRuntimes && snapshot.developerTools) ||
    (snapshot.workspaces.length &&
      (snapshot.nodeRuntimes || snapshot.developerTools))
  )
    throw new ScanCommandError('application_unavailable', 'transport');
  if (snapshot.nodeRuntimes) return 'node_runtimes';
  if (snapshot.developerTools) return 'javascript_caches';
  return 'workspaces';
}
export function snapshotGroup(
  snapshot: ScanSnapshot | null | undefined,
): ProviderGroup | null {
  if (!snapshot) return null;
  const scope = snapshotScope(snapshot);
  return scope === 'workspaces' ? null : scope;
}
const messages = {
  invalid_request: 'The scan request is invalid.',
  scope_empty: 'Select at least one enabled workspace to scan.',
  scope_too_large: 'The requested scan scope exceeds supported limits.',
  workspace_not_found: 'A requested workspace is no longer configured.',
  workspace_disabled: 'A requested workspace is disabled.',
  scan_busy: 'A scan is already in progress.',
  workspace_operation_in_progress: 'A workspace operation is in progress.',
  stale_epoch: 'The scan state changed. Reconnect and try again.',
  request_conflict:
    'Reconnect to resolve the previous scan request before starting a different scan.',
  session_not_found: 'This scan session is no longer available.',
  persistence_unavailable: 'Workspace configuration is unavailable. Try again.',
  resource_unavailable: 'Scan resources are unavailable. Try again.',
  application_unavailable: 'Scan services are unavailable. Try again.',
} as const;
export type ScanErrorCode = keyof typeof messages;
export interface ScanFailure {
  code: ScanErrorCode;
  message: string;
}
export class ScanCommandError extends Error implements ScanFailure {
  constructor(
    public readonly code: ScanErrorCode,
    public readonly source: 'backend' | 'transport' = 'backend',
  ) {
    super(
      source === 'transport'
        ? 'Scan status is unavailable. Reconnect to check progress.'
        : messages[code],
    );
    this.name = 'ScanCommandError';
  }
}
export function toScanCommandError(value: unknown): ScanCommandError {
  if (value instanceof ScanCommandError) return value;
  if (
    typeof value === 'object' &&
    value !== null &&
    'code' in value &&
    typeof value.code === 'string' &&
    Object.hasOwn(messages, value.code)
  )
    return new ScanCommandError(value.code as ScanErrorCode);
  return new ScanCommandError('application_unavailable', 'transport');
}
async function command<T>(
  name: string,
  invokeFn: ScanInvoke,
  args?: Record<string, unknown>,
): Promise<T> {
  try {
    return await (args === undefined
      ? invokeFn<T>(name)
      : invokeFn<T>(name, args));
  } catch (error) {
    throw toScanCommandError(error);
  }
}
export function startWorkspaceScan(
  request: ScanRequest,
  invokeFn: ScanInvoke = invoke,
): Promise<ScanSnapshot> {
  return command('start_workspace_scan', invokeFn, { request });
}
export function startProviderScan(
  request: ProviderScanRequest,
  invokeFn: ScanInvoke = invoke,
): Promise<ScanSnapshot> {
  return command('start_provider_scan', invokeFn, { request });
}
export function getWorkspaceScan(
  invokeFn: ScanInvoke = invoke,
): Promise<ScanStatus> {
  return command('get_workspace_scan', invokeFn);
}
export function getWorkspaceScanSession(
  sessionId: string,
  invokeFn: ScanInvoke = invoke,
): Promise<ScanSnapshot> {
  return command('get_workspace_scan_session', invokeFn, { sessionId });
}
export function cancelWorkspaceScan(
  sessionId: string,
  invokeFn: ScanInvoke = invoke,
): Promise<ScanSnapshot> {
  return command('cancel_workspace_scan', invokeFn, { sessionId });
}
