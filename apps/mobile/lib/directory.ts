import { fetchPractice, searchPractices } from "@app-zum-doc/directory-api"
import {
  defaultDoctorsOfficeEmailNotifications,
  defaultDoctorsOfficeTemporaryNotifications,
  WeekdayUtils,
  type Address,
  type DoctorService,
  type DoctorsOffice,
  type DoctorsOfficeOpeningHours,
  type DoctorsOfficeTemporaryNotifications,
  type TemporaryNotificationKey,
} from "@app-zum-doc/core/api"

const weekdays = WeekdayUtils.array
const directoryUrl = process.env.EXPO_PUBLIC_DIRECTORY_URL ?? "http://127.0.0.1:7402"

type DirectoryPractice = Awaited<ReturnType<typeof fetchPractice>>
type DirectoryTime = DirectoryPractice["openingHours"][string][number][0]

export function directoryBaseUrl(): string {
  return directoryUrl
}

export async function searchDirectoryOffices(input: {
  query: string
  specializationId?: string
  city?: string
}): Promise<DoctorsOffice[]> {
  const name = input.query.trim()
  const specializationId = input.specializationId?.trim() ?? ""
  if (name.length === 0 && specializationId.length === 0) {
    return []
  }
  const hits = await searchPractices(
    directoryUrl,
    name,
    specializationId.length > 0 ? specializationId : undefined,
  )
  const city = input.city?.trim().toLowerCase() ?? ""
  return hits
    .filter((hit) => city.length === 0 || hit.address.city.trim().toLowerCase() === city)
    .map((hit) => practiceToOffice(hit))
}

export async function fetchDirectoryOffice(id: string): Promise<DoctorsOffice> {
  return practiceToOffice(await fetchPractice(directoryUrl, id))
}

export async function resolveDirectoryDoctorId(
  practiceId: string,
  name: string,
): Promise<string | null> {
  if (practiceId.length > 0) {
    const office = await fetchDirectoryOffice(practiceId).catch(() => null)
    if (office != null) {
      return office.id
    }
  }
  const query = name.trim()
  if (query.length === 0) {
    return null
  }
  const hits = await searchDirectoryOffices({ query }).catch(() => [])
  const match = hits.find((hit) => hit.name === query) ?? hits[0]
  return match?.id ?? null
}

export async function fetchDirectoryPractice(id: string): Promise<DirectoryPractice> {
  return fetchPractice(directoryUrl, id)
}

export function practiceAddressLine(practice: DirectoryPractice): string {
  const address = practice.address
  return `${address.street} ${address.streetNumber}, ${address.postalCode} ${address.city}`
}

export function practiceToOffice(hit: DirectoryPractice, labels?: ReadonlyMap<string, string>): DoctorsOffice {
  const specializationIds = hit.specialization.filter((id) => id.trim().length > 0)
  const specialization = specializationIds
    .map((id) => labels?.get(id) ?? id)
    .join(", ")
  return {
    id: hit.id,
    name: hit.name,
    specialization,
    specializationIds,
    ...(hit.imageUri ? { imageUri: hit.imageUri } : {}),
    ...(hit.contact?.phone ? { phoneNumber: hit.contact.phone } : {}),
    ...(hit.contact?.fax ? { faxNumber: hit.contact.fax } : {}),
    ...(hit.contact?.website ? { websiteUrl: hit.contact.website } : {}),
    openingHours: openingHoursOf(hit),
    openingHoursNote: hit.openingHoursNote ?? "",
    address: addressOf(hit),
    onlineServices: hit.onlineServices,
    emailNotifications: defaultDoctorsOfficeEmailNotifications(),
    temporaryNotifications: notificationsOf(hit),
    services: servicesOf(hit.services),
    offers: servicesOf(hit.offers),
    doctors: [{
      id: hit.id,
      name: hit.name,
      ...(hit.imageUri ? { imageUri: hit.imageUri } : {}),
    }],
  }
}

function addressOf(hit: DirectoryPractice): Address {
  return {
    country: hit.address.country,
    ...(hit.address.province ? { province: hit.address.province } : {}),
    city: hit.address.city,
    postalCode: hit.address.postalCode,
    street: hit.address.street,
    streetNumber: hit.address.streetNumber,
  }
}

function openingHoursOf(hit: DirectoryPractice): DoctorsOfficeOpeningHours {
  return weekdays.reduce((hours, day) => {
    hours[day] = (hit.openingHours[day] ?? []).map(([start, end]) => (
      `${clock(start)} - ${clock(end)}`
    ))
    return hours
  }, {} as DoctorsOfficeOpeningHours)
}

function clock(time: DirectoryTime): string {
  return `${time.hour}:${String(time.minute).padStart(2, "0")}`
}

function notificationsOf(hit: DirectoryPractice): DoctorsOfficeTemporaryNotifications {
  const defaults = defaultDoctorsOfficeTemporaryNotifications()
  const source = hit.temporaryNotifications
  if (source === undefined) {
    return defaults
  }
  for (const key of Object.keys(defaults) as TemporaryNotificationKey[]) {
    const tile = source[key]
    if (tile === undefined) {
      continue
    }
    defaults[key] = {
      enabled: tile.enabled === true,
      title: tile.title ?? "",
      description: tile.description ?? "",
    }
  }
  return defaults
}

function servicesOf(items: DirectoryPractice["services"]): DoctorService[] {
  return (items ?? []).map((item, index) => ({
    id: `${index}-${item.name}`,
    name: item.name,
    ...(item.description ? { description: item.description } : {}),
    ...(item.url ? { url: item.url } : {}),
  }))
}
