const timestamp = /^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(?:\.\d{1,3})?Z$/

export function encodeJson(value: unknown): string {
  return JSON.stringify(markDates(value))
}

export function decodeJson<T>(value: string): T {
  return JSON.parse(value, (key, nested: unknown) => key === "$date" ? nested : reviveDate(nested)) as T
}

function markDates(value: unknown): unknown {
  if (value instanceof Date) {
    return { $date: value.toISOString() }
  }
  if (Array.isArray(value)) {
    return value.map((item) => markDates(item))
  }
  if (value !== null && typeof value === "object") {
    const marked: Record<string, unknown> = {}
    for (const [key, item] of Object.entries(value)) {
      marked[key] = markDates(item)
    }
    return marked
  }
  return value
}

function reviveDate(value: unknown): unknown {
  if (typeof value === "string" && timestamp.test(value)) {
    return new Date(value)
  }
  if (
    value !== null
    && typeof value === "object"
    && "$date" in value
    && typeof value.$date === "string"
    && Object.keys(value).length === 1
  ) {
    return new Date(value.$date)
  }
  return value
}
