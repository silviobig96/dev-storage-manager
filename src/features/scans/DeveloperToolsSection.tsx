import { useId, useLayoutEffect, useRef, useState } from 'react';
import { Section } from '../../components/content/Section';
import { DataList } from '../../components/content/DataList';
import { ListRow } from '../../components/content/ListRow';
import { Button } from '../../components/ui/Button';
import { FeedbackMessage } from '../../components/ui/FeedbackMessage';
import { StatusIndicator } from '../../components/ui/StatusIndicator';
import { providerLabels, groupLabels } from '../../lib/scanFormatting';
import type {
  ProviderGroup,
  ProviderResult,
  ScanMode,
  ScanSnapshot,
} from '../../lib/scans';
import { snapshotGroup } from '../../lib/scans';
import { NodeRuntimeResults } from './NodeRuntimeResults';
import { CoverageDetails, Measurements, VariantMetric } from './ScanSection';
import type { WorkspaceScanController } from './useWorkspaceScan';

const evidenceLabels: Record<ProviderResult['evidence'][number], string> = {
  npm_index_v5: 'Sibling index-v5 directory',
  yarn_classic_package: 'Yarn Classic package with a node_modules directory',
  yarn_modern_archive: 'Yarn Modern archive filename',
  pnpm_index_directory: 'Sibling index directory',
  pnpm_index_database: 'Sibling index.db file',
};

function outcomeText(row: ProviderResult, live: boolean) {
  switch (row.outcome) {
    case 'measured':
      return 'Measured contribution';
    case 'missing':
      return 'Default location missing';
    case 'unverified':
      return 'Location found; supported layout unverified';
    case 'unavailable':
      return row.evidence.length || row.explanation === 'invalid_measurement'
        ? 'Location found; measurement unavailable'
        : 'Measurement unavailable';
    case 'not_attempted':
      return live ? 'Awaiting measurement' : 'Not attempted';
  }
}

function toolsStatus(snapshot: ScanSnapshot, rows: ProviderResult[]) {
  if (snapshot.workerActive) {
    if (snapshot.state === 'stopping')
      return 'Stopping developer tools scan. Waiting for the filesystem operation to finish.';
    if (snapshot.state === 'cancelling')
      return 'Cancelling developer tools scan. Waiting for the worker to stop.';
    if (snapshot.state === 'validating')
      return 'Checking supported cache locations…';
    return 'Scanning developer tools…';
  }
  if (snapshot.state === 'cancelled')
    return 'Developer tools scan cancelled. Measurements are incomplete.';
  if (
    snapshot.state === 'completed' &&
    rows.length === 5 &&
    rows.every((row) => row.outcome === 'missing')
  )
    return 'No supported cache location found.';
  if (snapshot.state === 'completed' && rows.some((row) => row.metrics))
    return 'Developer tools scan completed within the declared scope.';
  if (snapshot.state === 'error')
    return 'Developer tools scan could not complete.';
  return 'Partial developer tools scan. Measurements are incomplete.';
}

function runtimeStatus(snapshot: ScanSnapshot) {
  if (snapshot.workerActive) {
    if (snapshot.state === 'stopping')
      return 'Stopping Node Runtimes scan. Waiting for the filesystem operation to finish.';
    if (snapshot.state === 'cancelling')
      return 'Cancelling Node Runtimes scan. Waiting for the worker to stop.';
    if (snapshot.state === 'validating')
      return 'Checking supported Node runtime locations…';
    return 'Scanning Node Runtimes…';
  }
  if (snapshot.state === 'cancelled')
    return 'Node Runtimes scan cancelled. Measurements are incomplete.';
  if (snapshot.state === 'error')
    return 'Node Runtimes scan could not complete.';
  if (snapshot.state === 'partial')
    return 'Partial Node Runtimes scan. Measurements are incomplete.';
  const managers = snapshot.nodeRuntimes!.managers;
  const locations = managers.flatMap((manager) => manager.locations);
  if (
    locations.length === 5 &&
    managers.every((manager) => !manager.versions.length) &&
    locations.every(
      (location) =>
        (location.outcome === 'checked' || location.outcome === 'missing') &&
        location.unverifiedCandidates === '0' &&
        location.unavailableCandidates === '0' &&
        location.cappedCandidates === '0',
    )
  )
    return 'No supported Node runtime locations with verified versions found.';
  return 'Node Runtimes scan completed within the declared scope.';
}

export function DeveloperToolsSection({
  scan,
  configurationBusy,
  openWorkspaces,
}: {
  scan: WorkspaceScanController;
  configurationBusy: boolean;
  openWorkspaces?: () => void;
}) {
  const retainedGroup = snapshotGroup(scan.snapshot);
  const pending =
    scan.pendingStart?.scope === 'tools' ? scan.pendingStart : null;
  const live = !!scan.snapshot?.workerActive;
  const [selection, setSelection] = useState<{
    group: ProviderGroup;
    session?: string;
  } | null>(null);
  const group =
    (live && retainedGroup) ||
    pending?.group ||
    (selection && selection.session === scan.snapshot?.sessionId
      ? selection.group
      : retainedGroup) ||
    'javascript_caches';
  const snapshot = retainedGroup === group ? scan.snapshot : null;
  const rows = snapshot?.developerTools?.variants ?? [];
  const isNode = group === 'node_runtimes';
  const lockReason = live
    ? 'The scan group is locked until the active scan stops.'
    : scan.pendingStart
      ? 'The scan group is locked until the original request is confirmed.'
      : scan.status !== 'ready'
        ? 'Check scan status before changing the group.'
        : null;
  const lockId = useId();
  const otherPending = scan.pendingStart?.scope === 'workspaces';
  const controls = useRef<HTMLDivElement>(null);
  const cancelFocused = useRef(false);
  useLayoutEffect(() => {
    if (snapshot?.workerActive || !cancelFocused.current) return;
    cancelFocused.current = false;
    if (document.activeElement !== document.body) return;
    const buttons = controls.current;
    const preferred =
      buttons?.querySelector<HTMLButtonElement>(
        `[data-mode="${snapshot?.mode}"]:enabled`,
      ) ?? buttons?.querySelector<HTMLButtonElement>('button:enabled');
    preferred?.focus();
  }, [snapshot?.workerActive, snapshot?.mode]);
  const canStart = (mode: ScanMode) =>
    !configurationBusy &&
    !live &&
    scan.status !== 'reconciling' &&
    (pending
      ? pending.mode === mode && pending.group === group
      : !otherPending && scan.status === 'ready');
  function statusMessage() {
    if (pending && live && !retainedGroup) {
      return scan.status === 'ready'
        ? 'A workspace scan is active. Open Workspaces to check progress or cancel it.'
        : 'The last known worker was scanning workspaces. Open Workspaces to check its status.';
    }
    if (pending && !live) {
      const label = groupLabels[pending.group];
      if (scan.status === 'reconciling')
        return 'Checking ' + label + ' request…';
      return (
        label +
        ' start is unconfirmed. Reconnect to check progress or retry the original request.'
      );
    }
    if (snapshot) {
      if (scan.status !== 'ready')
        return (
          'Checking ' +
          groupLabels[group] +
          ' status. Current progress is unconfirmed.'
        );
      return isNode ? runtimeStatus(snapshot) : toolsStatus(snapshot, rows);
    }
    if (otherPending || live)
      return 'Workspace scan controls are in Workspaces.';
    return isNode
      ? 'No Node Runtimes measurement yet.'
      : 'No developer tools measurement yet.';
  }
  return (
    <Section title="Developer tools">
      <label className="scan-group">
        Scan group
        <select
          aria-label="Scan group"
          value={group}
          disabled={!!lockReason}
          aria-describedby={lockReason ? lockId : undefined}
          onChange={(event) =>
            setSelection({
              group: event.target.value as ProviderGroup,
              session: scan.snapshot?.sessionId,
            })
          }
        >
          <option value="javascript_caches">JavaScript Caches</option>
          <option value="node_runtimes">Node Runtimes</option>
        </select>
      </label>
      {lockReason && (
        <p id={lockId} className="scan-caption">
          {lockReason}
        </p>
      )}
      {isNode ? (
        <p className="scan-caption">
          Check five standard NVM, fnm and Volta locations for stable Node
          versions. Quick and Deep scans both have limits. Custom locations,
          environment overrides, system installations, other managers,
          prerelease and architecture-specific names are outside this scan.
          Runtime directories can include bundled tools and per-version
          packages. The scan skips symbolic links, standalone global prefixes,
          Volta package images, downloads, aliases, shims and external
          configuration.
        </p>
      ) : (
        <p className="scan-caption">
          Check five default npm, Yarn and pnpm cache locations. Custom,
          redirected and other layouts are outside this scope. Both scan modes
          have limits.
        </p>
      )}
      <div className="scan-controls" ref={controls}>
        {(['quick', 'deep'] as const).map((mode) => (
          <Button
            key={mode}
            data-mode={mode}
            disabled={!canStart(mode)}
            aria-label={
              (mode === 'quick' ? 'Quick' : 'Deep') +
              (isNode ? ' Node Runtimes scan' : ' developer tools scan')
            }
            onClick={() => void scan.startDeveloperTools(mode, group)}
          >
            {mode === 'quick' ? 'Quick scan' : 'Deep scan'}
          </Button>
        ))}
        {snapshot?.workerActive && (
          <Button
            onFocus={() => {
              cancelFocused.current = true;
            }}
            onBlur={(event) => {
              if (event.relatedTarget) cancelFocused.current = false;
            }}
            disabled={scan.status !== 'ready'}
            onClick={() => void scan.cancel()}
          >
            {isNode
              ? 'Cancel Node Runtimes scan'
              : 'Cancel developer tools scan'}
          </Button>
        )}
        {scan.status === 'unavailable' && !otherPending && (
          <Button onClick={() => void scan.reconnect()}>
            Reconnect to scan status
          </Button>
        )}
        {(otherPending || (live && !snapshot)) && openWorkspaces && (
          <Button onClick={openWorkspaces}>Open Workspaces</Button>
        )}
      </div>
      <div className="scan-summary">
        <div
          role={snapshot || pending ? 'status' : undefined}
          aria-live={snapshot || pending ? 'polite' : undefined}
          aria-atomic={snapshot || pending ? true : undefined}
        >
          {statusMessage()}
        </div>
        {live && pending && (
          <p>
            The original {groupLabels[pending.group]} request is still
            unconfirmed.
          </p>
        )}
        {configurationBusy && (
          <p>Finish the workspace operation before starting a scan.</p>
        )}
        {scan.status === 'unavailable' &&
          !otherPending &&
          !snapshot &&
          !pending && <p>Reconnect to confirm scan availability.</p>}
        {scan.error?.source === 'backend' && !otherPending && (
          <FeedbackMessage tone="error">{scan.error.message}</FeedbackMessage>
        )}
        {snapshot && (!pending || live) && (
          <>
            {scan.status !== 'ready' && (
              <p>Last known developer tools measurements.</p>
            )}
            <p className="scan-caption">
              {groupLabels[group]} ·{' '}
              {snapshot.mode === 'quick' ? 'Quick' : 'Deep'} scan · Traversal
              checks attempted:{' '}
              {BigInt(snapshot.entryAttempts).toLocaleString('en-US')}
            </p>
            {snapshot.nodeRuntimes && (
              <NodeRuntimeResults
                snapshot={snapshot}
                managers={snapshot.nodeRuntimes.managers}
              />
            )}
            {rows.some((row) => row.metrics) && (
              <Measurements metrics={snapshot.metrics} />
            )}
            {rows.length > 0 && (
              <DataList>
                {rows.map((row) => (
                  <ListRow
                    key={row.rootId}
                    label={
                      <>
                        <strong>{providerLabels[row.rootId]}</strong>
                        <p>{row.locationLabel}</p>
                        <p>{outcomeText(row, snapshot.workerActive)}</p>
                        {row.evidence.map((code) => (
                          <p key={code}>Evidence: {evidenceLabels[code]}</p>
                        ))}
                        {row.metrics && (
                          <>
                            <VariantMetric
                              name="Logical"
                              coverage={row.metrics.logicalCoverage}
                              bytes={row.metrics.observedLogicalBytes}
                            />
                            <VariantMetric
                              name="Allocated"
                              coverage={row.metrics.allocatedCoverage}
                              bytes={row.metrics.observedAllocatedBytes}
                            />
                          </>
                        )}
                        {row.coveredByRootIds.length > 0 && (
                          <p>
                            Shared entries are accounted for in{' '}
                            {row.coveredByRootIds
                              .map((id) => providerLabels[id])
                              .join(', ')}
                            . Values show this variant’s additional
                            contribution.
                          </p>
                        )}
                      </>
                    }
                  />
                ))}
              </DataList>
            )}
            <CoverageDetails snapshot={snapshot} />
            {snapshot.failure && (
              <FeedbackMessage tone="error">
                {snapshot.failure.message}
              </FeedbackMessage>
            )}
            {rows.length > 0 &&
              rows.every(
                (row) => row.validatedProtection.safetyLevel === 'protected',
              ) && (
                <StatusIndicator tone="protected">
                  Protected · Cache data may be shared, in use or needed
                  offline. Reclaimable space is unknown.
                </StatusIndicator>
              )}
          </>
        )}
      </div>
    </Section>
  );
}
