export type PortalDate = {
  $date: string,
}

function isPortalDate(value: unknown): value is PortalDate {
  if (value == null || typeof value !== 'object') {
    return false
  }
  const record = value as Record<string, unknown>
  return Object.keys(record).length === 1 && typeof record['$date'] === 'string'
}

export function serializePortalJson(value: unknown): string {
  return JSON.stringify(value, function replacer(
    this: Record<string, unknown>,
    key: string,
    nested: unknown
  ) {
    const raw = this[key]
    if (raw instanceof Date) {
      const tagged: PortalDate = { $date: raw.toISOString() }
      return tagged
    }
    return nested
  })
}

export function parsePortalJson<T>(text: string): T {
  return JSON.parse(text, (_key, value: unknown) => {
    if (!isPortalDate(value)) {
      return value
    }
    return new Date(value.$date)
  }) as T
}
