type CatalogItem = {
  id: string,
  pzn: string,
  kind: string,
  name: string,
  ingredient: Array<{ id: string, name: string, strength: string }>,
  size?: "n1" | "n2" | "n3",
}

type SearchPage = {
  date: string,
  source: string,
  page: number,
  pageSize: number,
  hasMore: boolean,
  results: CatalogItem[],
}

type PznSearch = {
  date: string,
  source: string,
  hasResult: boolean,
  results: CatalogItem | null,
}

type ServiceProduct = {
  id: string,
  pzn: string,
  type: string,
  name: string,
  ingredient: CatalogItem["ingredient"] | null,
  packageSize?: string | null,
}

function serviceUrl(baseUrl: string, path: string): URL {
  const normalized = baseUrl.endsWith("/") ? baseUrl : `${baseUrl}/`
  return new URL(path, normalized)
}

async function readJson<T>(url: URL): Promise<T> {
  let response: Response
  try {
    response = await fetch(url)
  } catch {
    throw new Error("Medikamentensuche ist nicht erreichbar.")
  }
  if (!response.ok) {
    throw new Error("Medikamentensuche fehlgeschlagen.")
  }
  return await response.json() as T
}

function toSize(value: string | null | undefined): CatalogItem["size"] {
  const normalized = value?.trim().toLowerCase()
  if (normalized === "n1" || normalized === "n2" || normalized === "n3") {
    return normalized
  }
  return undefined
}

function toCatalogItem(product: ServiceProduct): CatalogItem {
  return {
    id: product.id,
    pzn: product.pzn,
    kind: product.type,
    name: product.name,
    ingredient: Array.isArray(product.ingredient) ? product.ingredient : [],
    size: toSize(product.packageSize),
  }
}

export async function searchMedications(
  baseUrl: string,
  params: { search?: string, page?: number },
): Promise<SearchPage> {
  const page = Math.max(1, params.page ?? 1)
  const search = (params.search ?? "").trim()
  if (/^\d{8}$/.test(search)) {
    const found = await searchMedicationByPzn(baseUrl, search)
    return {
      date: found.date,
      source: found.source,
      page: 1,
      pageSize: 20,
      hasMore: false,
      results: found.hasResult && found.results != null ? [found.results] : [],
    }
  }
  const url = serviceUrl(baseUrl, "search/name/")
  url.searchParams.set("q", search)
  url.searchParams.set("page", String(page))
  const body = await readJson<{
    date: string,
    source: string,
    page: number,
    pageSize: number,
    hasMore: boolean,
    results: ServiceProduct[],
  }>(url)
  return {
    date: body.date,
    source: body.source,
    page: body.page,
    pageSize: body.pageSize,
    hasMore: body.hasMore,
    results: body.results.map(toCatalogItem),
  }
}

export async function searchMedicationByPzn(baseUrl: string, pzn: string): Promise<PznSearch> {
  const url = serviceUrl(baseUrl, "search/pzn/")
  url.searchParams.set("pzn", pzn)
  const body = await readJson<{
    date: string,
    source: string,
    hasResult: boolean,
    results: ServiceProduct | null,
  }>(url)
  return {
    date: body.date,
    source: body.source,
    hasResult: body.hasResult,
    results: body.results == null ? null : toCatalogItem(body.results),
  }
}
