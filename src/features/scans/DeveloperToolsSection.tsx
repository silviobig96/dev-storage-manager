import { useLayoutEffect, useRef } from 'react';
import { Section } from '../../components/content/Section';
import { DataList } from '../../components/content/DataList';
import { ListRow } from '../../components/content/ListRow';
import { Button } from '../../components/ui/Button';
import { FeedbackMessage } from '../../components/ui/FeedbackMessage';
import { StatusIndicator } from '../../components/ui/StatusIndicator';
import {
  providerLabels,
  coverageLabels,
  exactScanBytes,
  formatScanBytes,
} from '../../lib/scanFormatting';
import type {
  Coverage,
  ProviderResult,
  ScanMode,
  ScanSnapshot,
} from '../../lib/scans';
import { CoverageDetails, Measurements } from './ScanSection';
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

function VariantMetric({
  name,
  coverage,
  bytes,
}: {
  name: 'Logical' | 'Allocated';
  coverage: Coverage;
  bytes: string | null;
}) {
  const value = coverage === 'unavailable' ? null : bytes;
  return (
    <p className="variant-metric">
      <span>
        {name} · <span className="numeric">{formatScanBytes(value)}</span>
      </span>
      {value !== null && (
        <span className="numeric">{exactScanBytes(value)}</span>
      )}
      <span>
        {name} coverage: {coverageLabels[coverage]}
      </span>
    </p>
  );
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

export function DeveloperToolsSection({
  scan,
  configurationBusy,
  openWorkspaces,
}: {
  scan: WorkspaceScanController;
  configurationBusy: boolean;
  openWorkspaces?: () => void;
}) {
  const snapshot = scan.snapshot?.developerTools ? scan.snapshot : null;
  const pending =
    scan.pendingStart?.scope === 'tools' ? scan.pendingStart : null;
  const rows = snapshot?.developerTools?.variants ?? [];
  const live = !!scan.snapshot?.workerActive;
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
      ? pending.mode === mode
      : !otherPending && scan.status === 'ready');
  const status = pending
    ? scan.status === 'reconciling'
      ? 'Checking developer tools request…'
      : 'Developer tools start is unconfirmed. Reconnect to check progress or retry the original request.'
    : snapshot && scan.status !== 'ready'
      ? 'Checking developer tools status. Current progress is unconfirmed.'
      : snapshot
        ? toolsStatus(snapshot, rows)
        : otherPending || live
          ? 'Workspace scan controls are in Workspaces.'
          : 'No developer tools measurement yet.';
  return (
    <Section title="Developer tools">
      <p className="scan-caption">
        Check five default npm, Yarn and pnpm cache locations. Custom,
        redirected and other layouts are outside this scope. Both scan modes
        have limits.
      </p>
      <div className="scan-controls" ref={controls}>
        {(['quick', 'deep'] as const).map((mode) => (
          <Button
            key={mode}
            data-mode={mode}
            disabled={!canStart(mode)}
            aria-label={
              mode === 'quick'
                ? 'Quick developer tools scan'
                : 'Deep developer tools scan'
            }
            onClick={() => void scan.startDeveloperTools(mode)}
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
            Cancel developer tools scan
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
          {status}
        </div>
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
        {snapshot && !pending && (
          <>
            {scan.status !== 'ready' && (
              <p>Last known developer tools measurements.</p>
            )}
            <p className="scan-caption">
              {snapshot.mode === 'quick' ? 'Quick' : 'Deep'} scan · Traversal
              checks attempted:{' '}
              {BigInt(snapshot.entryAttempts).toLocaleString('en-US')}
            </p>
            {rows.some((row) => row.metrics) && (
              <Measurements metrics={snapshot.metrics} />
            )}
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
                          . Values show this variant’s additional contribution.
                        </p>
                      )}
                    </>
                  }
                />
              ))}
            </DataList>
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
