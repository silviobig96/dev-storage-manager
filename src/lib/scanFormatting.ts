import type { Coverage, ProviderRootId } from './scans';
/** Display precision never passes through floating point. Exact bytes accompany it. */
export function formatScanBytes(value: string | null): string {
  if (value === null) return 'Not available';
  const bytes = BigInt(value);
  const units = ['B', 'KiB', 'MiB', 'GiB', 'TiB', 'PiB', 'EiB'];
  let unit = 0;
  let divisor = 1n;
  while (bytes >= divisor * 1024n && unit < units.length - 1) {
    divisor *= 1024n;
    unit += 1;
  }
  const tenths = (bytes * 10n) / divisor;
  const fraction = tenths % 10n;
  return `${tenths / 10n}${fraction === 0n ? '' : `.${fraction}`} ${units[unit]}`;
}
export function exactScanBytes(value: string | null): string {
  return value === null
    ? 'Not available'
    : `${BigInt(value).toLocaleString('en-US')} bytes`;
}

export const providerLabels = {
  npm_cacache: 'npm cache content-v2',
  yarn_classic_v6: 'Yarn Classic v6 registry packages',
  yarn_modern_global: 'Modern Yarn global cache archives',
  pnpm_store_v10: 'pnpm v10 store files',
  pnpm_store_v11: 'pnpm v11 store files',
} satisfies Record<ProviderRootId, string>;

export const coverageLabels: Record<Coverage, string> = {
  complete_within_policy: 'Complete within declared scope',
  partial: 'Partial',
  unavailable: 'Not available',
};
