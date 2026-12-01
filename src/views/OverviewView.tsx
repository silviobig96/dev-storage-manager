import { snapshotGroup } from '../lib/scans';
import type { HealthState } from '../App';
import { ContentHeader } from '../components/content/ContentHeader';
import { Section } from '../components/content/Section';
import { DataList } from '../components/content/DataList';
import { ListRow } from '../components/content/ListRow';
import { EmptyState } from '../components/content/EmptyState';
import { AppIcon } from '../components/ui/AppIcon';
import { StatusIndicator } from '../components/ui/StatusIndicator';
import './OverviewView.css';
import type { ReactNode, Ref } from 'react';
import type { WorkspaceScanController } from '../features/scans/useWorkspaceScan';
import { Button } from '../components/ui/Button';
import { DeveloperToolsSection } from '../features/scans/DeveloperToolsSection';
import { ScanSummary } from '../features/scans/ScanSection';

export function OverviewView({
  healthState,
  headingRef,
  openWorkspaces,
  configurationBusy = false,
  setup,
  scan,
}: {
  healthState: HealthState;
  openWorkspaces?: () => void;
  configurationBusy?: boolean;
  headingRef?: Ref<HTMLHeadingElement>;
  setup?: ReactNode;
  scan?: WorkspaceScanController;
}) {
  return (
    <div className="overview-view">
      <ContentHeader
        title="Overview"
        headingRef={headingRef}
        description="Developer storage on this Mac."
      />
      {setup}
      <Section title="Storage overview">
        {scan &&
        !snapshotGroup(scan.snapshot) &&
        (scan.snapshot ||
          (scan.status !== 'ready' && scan.pendingStart?.scope !== 'tools')) ? (
          <>
            <ScanSummary scan={scan} />
            {(scan.status === 'unavailable' ||
              scan.snapshot?.workerActive ||
              scan.pendingStart?.scope === 'workspaces') && (
              <p className="scan-caption">
                Open Workspaces to reconnect and check scan status.{' '}
                {openWorkspaces && (
                  <Button onClick={openWorkspaces}>
                    Open workspace analysis
                  </Button>
                )}
              </p>
            )}
          </>
        ) : (
          <EmptyState
            title={
              snapshotGroup(scan?.snapshot)
                ? 'No current workspace measurement'
                : 'No storage analysis yet'
            }
            description="Start an explicit scan from Workspaces to measure configured folders."
          />
        )}
      </Section>
      {scan && (
        <DeveloperToolsSection
          scan={scan}
          configurationBusy={configurationBusy}
          openWorkspaces={openWorkspaces}
        />
      )}
      <Section title="Safety posture">
        <DataList>
          <ListRow
            icon={<AppIcon name="lock" />}
            label="Local-first"
            description="Your information stays on this Mac. No telemetry or network access."
          />
          <ListRow
            icon={<AppIcon name="check" />}
            label="No automatic deletion"
            description="Cleanup will always require explicit selection and confirmation."
          />
        </DataList>
      </Section>
      <div
        className="foundation-health"
        role="status"
        aria-live="polite"
        aria-atomic="true"
      >
        {healthState.status === 'loading' && (
          <StatusIndicator>Connecting to desktop foundation…</StatusIndicator>
        )}
        {healthState.status === 'connected' && (
          <>
            <StatusIndicator>Foundation connected</StatusIndicator>
            <span className="numeric">
              Schema {healthState.health.databaseSchemaVersion}
            </span>
          </>
        )}
        {healthState.status === 'unavailable' && (
          <StatusIndicator tone="error">
            Desktop core is unavailable. Restart the app and try again.
          </StatusIndicator>
        )}
      </div>
    </div>
  );
}
