import userEvent from '@testing-library/user-event';
import { runtimeSnapshot } from './scanTestFixtures';
import { fireEvent, render, screen, within } from '@testing-library/react';
import { expect, it } from 'vitest';
import { OverviewView } from '../../views/OverviewView';
import {
  providerVariants as variants,
  providerRow as row,
  scanController,
  scanMetrics,
  scanSnapshot,
} from './scanTestFixtures';
import type { ProviderResult, ScanSnapshot } from '../../lib/scans';

function show(rows: ProviderResult[], overrides: Partial<ScanSnapshot> = {}) {
  render(
    <OverviewView
      healthState={{ status: 'loading' }}
      scan={scanController({
        snapshot: scanSnapshot({
          workspaces: [],
          developerTools: { variants: rows },
          ...overrides,
        }),
      })}
    />,
  );
  return within(screen.getByRole('region', { name: 'Developer tools' }));
}
it('names each fixed payload and reports both exact observations, coverage and shared contributions', () => {
  const tools = show(
    [
      row(0, {
        outcome: 'measured',
        explanation: 'recognized_protected_cache',
        metrics: scanMetrics({
          observedLogicalBytes: '9007199254740993',
          observedAllocatedBytes: null,
          allocatedCoverage: 'unavailable',
        }),
      }),
      row(1, {
        outcome: 'measured',
        explanation: 'recognized_protected_cache',
        metrics: scanMetrics({
          observedLogicalBytes: '0',
          observedAllocatedBytes: null,
          allocatedCoverage: 'unavailable',
        }),
        coveredByRootIds: ['npm_cacache'],
      }),
      row(2, {
        outcome: 'unavailable',
        explanation: 'measurement_unavailable',
        evidence: ['yarn_modern_archive'],
      }),
      row(3),
      row(4),
    ],
    {
      state: 'partial',
      stopReason: 'entry_limit',
      diagnostics: [
        {
          workspaceId: null,
          providerRootId: 'pnpm_store_v10',
          code: 'root_denied',
          message: 'Access to the cache folder was denied.',
          severity: 'warning',
          count: '1',
        },
      ],
    },
  );
  for (const [, label] of variants)
    expect(tools.getByText(label)).toBeVisible();
  expect(tools.getByText('9,007,199,254,740,993 bytes')).toBeVisible();
  expect(tools.getByText('0 bytes')).toBeVisible();
  expect(
    tools.getAllByText(/Allocated coverage: Not available/i).length,
  ).toBeGreaterThan(0);
  expect(tools.getByText(/accounted for in npm/i)).toBeVisible();
  expect(
    tools.getByText(/Location found; measurement unavailable/i),
  ).toBeVisible();
  expect(tools.getByText(/entry limit/i)).toBeVisible();
  expect(
    tools.getByText(/pnpm.*v10.*Access to the cache folder was denied/i),
  ).toBeVisible();
  expect(tools.getByText(/Protected.*shared/i)).toBeVisible();
  expect(
    tools.getByText(/custom, redirected and other layouts/i),
  ).toBeVisible();
  expect(
    tools.queryByRole('button', { name: /clean|delete|remove/i }),
  ).toBeNull();
  expect(
    within(
      screen.getByRole('region', { name: 'Storage overview' }),
    ).queryByText(/bytes|GiB/),
  ).toBeNull();
});
const markers = [
  ['npm_index_v5', 'Sibling index-v5 directory'],
  [
    'yarn_classic_package',
    'Yarn Classic package with a node_modules directory',
  ],
  ['yarn_modern_archive', 'Yarn Modern archive filename'],
  ['pnpm_index_directory', 'Sibling index directory'],
  ['pnpm_index_database', 'Sibling index.db file'],
] as const;

it('displays the observed marker in each verified row', () => {
  const tools = show(
    markers.map(([code], i) =>
      row(i, {
        outcome: i === 2 ? 'unavailable' : 'measured',
        evidence: [code],
        metrics: i === 2 ? null : scanMetrics(),
      }),
    ),
  );
  markers.forEach(([, label], i) => {
    expect(
      within(tools.getByText(row(i).locationLabel).closest('li')!).getByText(
        'Evidence: ' + label,
      ),
    ).toBeVisible();
  });
});

it.each([true, false])(
  'distinguishes five missing locations from an unattempted cancelled scan (%s)',
  (missing) => {
    const tools = show(
      variants.map((_, i) =>
        row(
          i,
          missing
            ? {}
            : { outcome: 'not_attempted', explanation: 'not_attempted' },
        ),
      ),
      { state: missing ? 'completed' : 'cancelled', coverage: 'unavailable' },
    );
    expect(tools.getByRole('status')).toHaveTextContent(
      missing ? 'No supported cache location found.' : /cancelled/i,
    );
    expect(tools.queryByText(/^Evidence:/)).toBeNull();
    if (!missing)
      expect(
        tools.queryByText(/No supported cache location found/i),
      ).toBeNull();
    expect(tools.queryByText(/\d bytes/)).toBeNull();
  },
);

it('hides retained tools measurements and offers only the originally requested mode after a lost start', () => {
  render(
    <OverviewView
      healthState={{ status: 'loading' }}
      scan={scanController({
        status: 'unavailable',
        pendingStart: {
          scope: 'tools',
          mode: 'deep',
          group: 'javascript_caches',
        },
        snapshot: scanSnapshot({
          workspaces: [],
          developerTools: {
            variants: [row(0, { outcome: 'measured', metrics: scanMetrics() })],
          },
        }),
      })}
    />,
  );
  const tools = within(screen.getByRole('region', { name: 'Developer tools' }));
  expect(tools.getByRole('status')).toHaveTextContent(/unconfirmed/i);
  expect(tools.queryByText(/bytes|GiB/)).toBeNull();
  expect(
    tools.getByRole('button', { name: 'Quick developer tools scan' }),
  ).toBeDisabled();
  expect(
    tools.getByRole('button', { name: 'Deep developer tools scan' }),
  ).toBeEnabled();
  expect(tools.getByRole('button', { name: /Reconnect/ })).toBeEnabled();
});

it.each([true, false])(
  'restores disappearing Cancel focus only if it was in use (%s)',
  (active) => {
    const view = (workerActive: boolean) => (
      <OverviewView
        healthState={{ status: 'loading' }}
        scan={scanController({
          snapshot: scanSnapshot({
            workerActive,
            state: workerActive ? 'running' : 'cancelled',
            mode: 'deep',
            workspaces: [],
            developerTools: { variants: [] },
          }),
        })}
      />
    );
    const { rerender } = render(view(true));
    const cancel = screen.getByRole('button', {
      name: 'Cancel developer tools scan',
    });
    if (active) {
      cancel.focus();
      fireEvent.click(cancel);
    }
    rerender(view(false));
    const deep = screen.getByRole('button', {
      name: 'Deep developer tools scan',
    });
    if (active) expect(deep).toHaveFocus();
    else expect(deep).not.toHaveFocus();
  },
);

it.each(['quick', 'deep'] as const)(
  'selects a group independently and starts an explicit %s scan',
  async (mode) => {
    const scan = scanController();
    render(<OverviewView healthState={{ status: 'loading' }} scan={scan} />);
    const selector = screen.getByRole('combobox', { name: 'Scan group' });
    expect(selector).toHaveValue('javascript_caches');
    await userEvent.tab();
    expect(selector).toHaveFocus();
    await userEvent.selectOptions(selector, 'node_runtimes');
    expect(scan.startDeveloperTools).not.toHaveBeenCalled();
    expect(screen.getByText(/custom locations/i)).toBeVisible();
    const name = mode === 'quick' ? 'Quick' : 'Deep';
    await userEvent.click(
      screen.getByRole('button', { name: name + ' Node Runtimes scan' }),
    );
    expect(scan.startDeveloperTools).toHaveBeenCalledExactlyOnceWith(
      mode,
      'node_runtimes',
    );
  },
);

it('keeps observed contributions within their group, including duplicate versions and unknown allocation', async () => {
  const snapshot = runtimeSnapshot();
  render(
    <OverviewView
      healthState={{ status: 'loading' }}
      scan={scanController({ snapshot })}
    />,
  );
  const tools = within(screen.getByRole('region', { name: 'Developer tools' }));
  const selector = tools.getByRole('combobox', { name: 'Scan group' });
  expect(selector).toHaveValue('node_runtimes');
  expect(tools.getByRole('heading', { name: 'fnm' })).toBeVisible();
  const versions = tools.getAllByText('Node 20.1.0');
  expect(versions).toHaveLength(2);
  const first = within(versions[0]!.closest('li')!);
  const second = within(versions[1]!.closest('li')!);
  expect(
    first.getByText('~/.local/share/fnm/node-versions/v20.1.0/installation'),
  ).toBeVisible();
  expect(
    second.getByText('~/.fnm/node-versions/v20.1.0/installation'),
  ).toBeVisible();
  expect(
    first.getByText(/bin\/node.*regular file.*execute bit/i),
  ).toBeVisible();
  expect(first.getByText('Protected')).toBeVisible();
  expect(first.getByText('0 bytes')).toBeVisible();
  expect(first.getByText(/allocated coverage: Not available/i)).toBeVisible();
  expect(second.getByText(/counted under.*local\/share\/fnm/i)).toBeVisible();
  expect(tools.getByText(/fnm.*20\.1\.0.*fixture diagnostic/i)).toBeVisible();
  expect(
    within(
      screen.getByRole('region', { name: 'Storage overview' }),
    ).queryByText(/bytes/i),
  ).toBeNull();
  await userEvent.selectOptions(selector, 'javascript_caches');
  expect(tools.queryByText('Node 20.1.0')).toBeNull();
  expect(tools.queryByText(/bytes/i)).toBeNull();
  await userEvent.selectOptions(selector, 'node_runtimes');
  expect(tools.getAllByText('Node 20.1.0')).toHaveLength(2);
});

it.each(['completed', 'partial', 'cancelled'] as const)(
  'distinguishes %s discovery without observations',
  (state) => {
    const snapshot = runtimeSnapshot();
    snapshot.state = state;
    for (const manager of snapshot.nodeRuntimes!.managers) {
      manager.versions = [];
      manager.metrics = null;
      for (const location of manager.locations) location.outcome = 'missing';
    }
    if (state === 'partial') {
      const locations = snapshot.nodeRuntimes!.managers[1]!.locations;
      locations[0]!.outcome = 'unverified';
      locations[1]!.outcome = 'unavailable';
      locations[2]!.outcome = 'limited';
    }
    render(
      <OverviewView
        healthState={{ status: 'loading' }}
        scan={scanController({ snapshot })}
      />,
    );
    const tools = within(
      screen.getByRole('region', { name: 'Developer tools' }),
    );
    const status = tools.getByRole('status');
    expect(status).toHaveTextContent(
      state === 'completed'
        ? 'No supported Node runtime locations with verified versions found'
        : new RegExp(state, 'i'),
    );
    if (state === 'partial') {
      expect(tools.getByText(/layout unverified/i)).toBeVisible();
      expect(tools.getByText(/location unavailable/i)).toBeVisible();
      expect(tools.getByText(/discovery limit/i)).toBeVisible();
    }
    expect(tools.queryByText(/\d bytes/)).toBeNull();
  },
);

it('locks the selector to the active group, explains the lock and restores Node Cancel focus', () => {
  const snapshot = runtimeSnapshot();
  const view = (workerActive: boolean) => (
    <OverviewView
      healthState={{ status: 'loading' }}
      scan={scanController({
        snapshot: {
          ...snapshot,
          workerActive,
          state: workerActive ? 'running' : 'cancelled',
        },
      })}
    />
  );
  const { rerender } = render(view(true));
  const selector = screen.getByRole('combobox', { name: 'Scan group' });
  expect(selector).toBeDisabled();
  expect(selector).toHaveAccessibleDescription(/scan.*(running|active|stop)/i);
  screen.getByRole('button', { name: 'Cancel Node Runtimes scan' }).focus();
  rerender(view(false));
  expect(
    screen.getByRole('button', { name: 'Quick Node Runtimes scan' }),
  ).toHaveFocus();
  expect(selector).toBeEnabled();
});

it('explains the version inference and shows independent policy, verification and limit counts', () => {
  const snapshot = runtimeSnapshot();
  const location = snapshot.nodeRuntimes!.managers[1]!.locations[0]!;
  Object.assign(location, {
    outcome: 'limited',
    cappedCandidates: '2',
    unverifiedCandidates: '3',
    unavailableCandidates: '4',
    policyExcludedEntries: '5',
  });
  render(
    <OverviewView
      healthState={{ status: 'loading' }}
      scan={scanController({ snapshot })}
    />,
  );
  const version = within(screen.getAllByText('Node 20.1.0')[0]!.closest('li')!);
  expect(
    version.getByText(
      /Node runtime directory.*version inferred from the directory name/i,
    ),
  ).toBeVisible();
  expect(
    screen.getByText(
      /Discovery limit reached.*2 limited.*4 unavailable.*3 unverified.*5 excluded by policy/,
    ),
  ).toBeVisible();
});

it('keeps a foreign active worker cancellable without labelling it as the pending group', () => {
  render(
    <OverviewView
      healthState={{ status: 'loading' }}
      scan={scanController({
        pendingStart: { scope: 'tools', mode: 'deep', group: 'node_runtimes' },
        snapshot: scanSnapshot({
          workspaces: [],
          workerActive: true,
          state: 'running',
          developerTools: { variants: [row(0)] },
        }),
      })}
    />,
  );
  expect(screen.getByRole('combobox', { name: 'Scan group' })).toHaveValue(
    'javascript_caches',
  );
  expect(
    screen.getByRole('button', { name: 'Cancel developer tools scan' }),
  ).toBeEnabled();
  expect(
    screen.getByText(/original Node Runtimes request is still unconfirmed/i),
  ).toBeVisible();
  expect(
    screen.queryByRole('button', { name: 'Deep Node Runtimes scan' }),
  ).toBeNull();
});

it('keeps partial version contributions while unavailable and unattempted rows have no bytes', () => {
  const snapshot = runtimeSnapshot();
  const manager = snapshot.nodeRuntimes!.managers[1]!;
  manager.versions.push(
    ...(['unavailable', 'not_attempted'] as const).map((outcome, index) => ({
      ...manager.versions[0]!,
      version: `22.0.${index}`,
      outcome,
      metrics: null,
      coverage: 'unavailable' as const,
    })),
  );
  render(
    <OverviewView
      healthState={{ status: 'loading' }}
      scan={scanController({ snapshot })}
    />,
  );
  const group = within(screen.getByRole('group', { name: 'fnm' }));
  expect(group.getAllByText('0 bytes').length).toBeGreaterThan(1);
  for (const [version, message] of [
    ['22.0.0', 'Measurement unavailable'],
    ['22.0.1', 'Measurement not attempted'],
  ]) {
    const row = within(group.getByText('Node ' + version).closest('li')!);
    expect(row.getByText(message!)).toBeVisible();
    expect(row.queryByText(/bytes/i)).toBeNull();
    expect(row.getByText('Protected')).toBeVisible();
  }
});

it('directs a pending Node request to the recovered active workspace scan', () => {
  render(
    <OverviewView
      healthState={{ status: 'loading' }}
      openWorkspaces={() => {}}
      scan={scanController({
        pendingStart: { scope: 'tools', mode: 'deep', group: 'node_runtimes' },
        snapshot: scanSnapshot({ workerActive: true, state: 'running' }),
      })}
    />,
  );
  const tools = within(screen.getByRole('region', { name: 'Developer tools' }));
  expect(tools.getByRole('status')).toHaveTextContent(
    /workspace scan is active.*open workspaces/i,
  );
  expect(tools.getByRole('status')).not.toHaveTextContent(/reconnect|retry/i);
  expect(
    tools.getByText(/original Node Runtimes request is still unconfirmed/i),
  ).toBeVisible();
  expect(tools.getByRole('button', { name: 'Open Workspaces' })).toBeEnabled();
  expect(
    tools.getByRole('button', { name: 'Deep Node Runtimes scan' }),
  ).toBeDisabled();
  expect(tools.queryByRole('button', { name: /reconnect/i })).toBeNull();
});
