type DirectoryTime = {
  hour: number,
  minute: number,
}

type DirectoryPractice = {
  id: string,
  name: string,
  specialization: string[],
  imageUri?: string,
  inbox: {
    keyId: string,
    publicKey: number[],
  },
  contact?: {
    phone?: string,
    email?: string,
    website?: string,
    fax?: string,
  },
  openingHours: Record<string, Array<[DirectoryTime, DirectoryTime]>>,
  openingHoursNote?: string,
  address: {
    country: string,
    province?: string,
    city: string,
    postalCode: string,
    street: string,
    streetNumber: number,
  },
  onlineServices: {
    orderPrescriptions: boolean,
    shipPrescriptionByMail: boolean,
    orderReferrals: boolean,
    receiveDocuments: boolean,
    requestAppointments: boolean,
  },
  temporaryNotifications?: Record<string, { enabled?: boolean, title?: string, description?: string }>,
  services?: Array<{ name: string, description?: string, url?: string }>,
  offers?: Array<{ name: string, description?: string, url?: string }>,
}

function endpoint(baseUrl: string, path: string): URL {
  const normalized = baseUrl.endsWith("/") ? baseUrl : `${baseUrl}/`
  return new URL(path, normalized)
}

async function readJson<T>(response: Response): Promise<T> {
  const body = await response.json() as T & { error?: string }
  if (!response.ok) {
    throw new Error(body.error ?? `directory returned ${response.status}`)
  }
  return body
}

export async function searchPractices(
  baseUrl: string,
  query: string,
  specialization?: string,
): Promise<DirectoryPractice[]> {
  const url = endpoint(baseUrl, "v1/search")
  const name = query.trim()
  const specializationId = specialization?.trim() ?? ""
  if (name.length > 0) {
    url.searchParams.set("q", name)
  }
  if (specializationId.length > 0) {
    url.searchParams.set("specialization", specializationId)
  }
  const response = await fetch(url)
  const body = await readJson<{ hits?: DirectoryPractice[] }>(response)
  return body.hits ?? []
}

export async function fetchPractice(baseUrl: string, id: string): Promise<DirectoryPractice> {
  const response = await fetch(endpoint(baseUrl, `v1/practices/${encodeURIComponent(id)}`))
  return readJson<DirectoryPractice>(response)
}
