/** Pure label rules for the cross-scope breadcrumb badge. */

/** Badge text for a symbol with local, external and indirect references. */
export function breadcrumbBadge(
  local: number,
  external: number,
  indirect: number,
  exported: boolean
): string {
  if (external > 0) {
    return `${local} local \u00b7 ${external} external${exported ? ' (exported)' : ''}`;
  }
  if (indirect > 0) {
    return `${local} direct \u00b7 ${indirect} indirect refs`;
  }
  return `${local} callers`;
}

/** True when the badge should open the trace popover. */
export function hasBreadcrumbDetail(
  external: number,
  indirect: number,
  exports: number
): boolean {
  return external > 0 || indirect > 0 || exports > 0;
}
