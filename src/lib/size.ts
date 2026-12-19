/**
 * A download size the way people read it: "1.1 GB", "26 MB".
 *
 * Binary units labelled GB / MB, as Windows Explorer and most download pages
 * do, so the number matches what people see on their disk afterwards.
 */
export function formatSize(bytes: number): string {
  const gb = bytes / 1024 ** 3;
  if (gb >= 1) return `${gb.toFixed(1)} GB`;
  const mb = bytes / 1024 ** 2;
  return `${Math.max(1, Math.round(mb))} MB`;
}
