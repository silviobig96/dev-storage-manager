import { DataList } from '../../components/content/DataList';
import { ListRow } from '../../components/content/ListRow';
import {
  coverageLabels,
  managerLabels,
  runtimeParents,
  runtimePath,
} from '../../lib/scanFormatting';
import type {
  RuntimeLocation,
  RuntimeManagerResult,
  RuntimeVersionResult,
  ScanSnapshot,
} from '../../lib/scans';
import { Measurements, VariantMetric } from './ScanSection';

const locationOutcomes = {
  checked: 'Location checked',
  missing: 'Default location missing',
  unverified: 'Layout unverified',
  unavailable: 'Location unavailable',
  limited: 'Discovery limit reached',
  not_attempted: 'Location not attempted',
} satisfies Record<RuntimeLocation['outcome'], string>;

function locationCounts(location: RuntimeLocation) {
  const counts = [
    [location.cappedCandidates, 'limited'],
    [location.unavailableCandidates, 'unavailable'],
    [location.unverifiedCandidates, 'unverified'],
    [location.policyExcludedEntries, 'excluded by policy'],
  ];
  return counts
    .filter(([count]) => count !== '0')
    .map(([count, label]) => count + ' ' + label)
    .join(' · ');
}

function VersionRow({ row }: { row: RuntimeVersionResult }) {
  const owners = row.coveredBy.map(
    (owner) => managerLabels[owner.manager] + ' ' + runtimePath(owner),
  );
  return (
    <ListRow
      label={
        <>
          <strong>Node {row.version}</strong>
          <p>{runtimePath(row)}</p>
          <p>
            Node runtime directory · Version inferred from the directory name
          </p>
          {row.evidence === 'executable_node_marker' && (
            <p>Evidence: bin/node is a regular file with an execute bit set.</p>
          )}
          <p>Version coverage: {coverageLabels[row.coverage]}</p>
          {row.outcome === 'not_attempted' && <p>Measurement not attempted</p>}
          {row.outcome === 'unavailable' && <p>Measurement unavailable</p>}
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
          {owners.length > 0 && (
            <p>
              Counted under {owners.join(', ')}. The values above show this
              version’s additional contribution.
            </p>
          )}
          {row.validatedProtection.safetyLevel === 'protected' && (
            <p>Protected</p>
          )}
        </>
      }
    />
  );
}

export function NodeRuntimeResults({
  snapshot,
  managers,
}: {
  snapshot: ScanSnapshot;
  managers: RuntimeManagerResult[];
}) {
  return (
    <>
      {managers.some((manager) => manager.metrics) && (
        <Measurements metrics={snapshot.metrics} />
      )}
      {managers.map((manager) => (
        <div
          key={manager.manager}
          className="runtime-manager"
          role="group"
          aria-labelledby={'runtime-' + manager.manager}
        >
          <h3 id={'runtime-' + manager.manager}>
            {managerLabels[manager.manager]}
          </h3>
          <p className="scan-caption">
            Manager coverage: {coverageLabels[manager.coverage]}
          </p>
          {manager.metrics && <Measurements metrics={manager.metrics} />}
          <DataList>
            {manager.locations.map((location) => (
              <ListRow
                key={location.layout}
                label={runtimeParents[location.layout]}
                description={[
                  locationOutcomes[location.outcome],
                  locationCounts(location),
                ]
                  .filter(Boolean)
                  .join(' · ')}
              />
            ))}
            {manager.versions.map((row) => (
              <VersionRow key={runtimePath(row)} row={row} />
            ))}
          </DataList>
        </div>
      ))}
      {managers.some((manager) => manager.versions.length > 0) && (
        <p className="scan-caption">Reclaimable space is unknown.</p>
      )}
    </>
  );
}
