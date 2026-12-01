import { fireEvent, render, screen, within } from '@testing-library/react';
import { expect, it } from 'vitest';
import { OverviewView } from '../../views/OverviewView';
import { scanController, scanMetrics, scanSnapshot } from './scanTestFixtures';
import type { ProviderResult, ScanSnapshot } from '../../lib/scans';

const variants = [
  ['npm_cacache', '~/.npm/_cacache/content-v2'],
  ['yarn_classic_v6', '~/Library/Caches/Yarn/v6'],
  ['yarn_modern_global', '~/.yarn/berry/cache'],
  ['pnpm_store_v10', '~/Library/pnpm/store/v10/files'],
  ['pnpm_store_v11', '~/Library/pnpm/store/v11/files'],
] as const;

function row(
  index: number,
  overrides: Partial<ProviderResult> = {},
): ProviderResult {
  const [rootId, locationLabel] = variants[index]!;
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
        pendingStart: { scope: 'tools', mode: 'deep' },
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
