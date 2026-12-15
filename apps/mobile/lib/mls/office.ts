import { Office, type PracticeHit } from "@app-zum-doc/openmls-typescript-wrapper"
import { recordCommunicationRequest } from "@/lib/database/communication-requests"
import { encodeBase64, groupBytes } from "@/lib/mls/bytes"
import { createPlatformStores } from "@/lib/mls/secret-store"
import { openTcpRelay } from "@/lib/mls/relay"
import { DeviceSession } from "@/lib/mls/session"

const directoryUrl = process.env.EXPO_PUBLIC_DIRECTORY_URL ?? "http://127.0.0.1:7402"
const inboxUrl = process.env.EXPO_PUBLIC_INBOX_URL ?? "http://127.0.0.1:7404"
const portalUrl = process.env.EXPO_PUBLIC_PORTAL_URL ?? "http://127.0.0.1:7401"
const relayHost = process.env.EXPO_PUBLIC_RELAY_HOST ?? "127.0.0.1"
const relayPort = Number(process.env.EXPO_PUBLIC_RELAY_PORT ?? "7400")
const communicationRequestText = "Please allow me to communicate. This request includes my key for that conversation."

let officePromise: Promise<{ office: Office, session: DeviceSession }> | null = null

async function openOffice(): Promise<{ office: Office, session: DeviceSession }> {
  const session = new DeviceSession()
  const office = new Office(
    session,
    directoryUrl,
    openTcpRelay(relayHost, relayPort),
    createPlatformStores(),
    portalUrl,
  )
  await office.load()
  const device = await office.deviceSecret()
  if (device !== null) {
    session.importDevice(device)
  }
  for (const group of await office.groups()) {
    const secret = await office.groupSecret(group.group)
    if (secret !== null) {
      session.importGroup(groupBytes(group.group), secret)
    }
  }
  return { office, session }
}

export async function getOffice(): Promise<Office> {
  officePromise ??= openOffice()
  return officePromise.then((opened) => opened.office)
}

export async function practiceGroupId(doctorId: string, name: string): Promise<string | null> {
  const office = await getOffice()
  await office.syncPortal()
  const groups = await office.groups()
  const direct = groups.find((group) => group.practice === doctorId || group.name === name)
  if (direct !== undefined) {
    return direct.group
  }
  const hit = await findPractice(office, doctorId, name)
  if (hit === null) {
    return null
  }
  return groups.find((group) => group.practice === hit.practice)?.group ?? null
}

export async function requestCommunicationPermission(doctorId: string, name: string): Promise<void> {
  const office = await getOffice()
  const hit = await findPractice(office, doctorId, name)
  if (hit === null) {
    throw new Error("practice was not found")
  }
  const sealed = await office.prepareCommunicationRequest(hit, communicationRequestText)
  const response = await fetch(`${inboxUrl}/v1/inboxes/${encodeURIComponent(hit.practice)}/messages`, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ messageCipher: encodeBase64(sealed) }),
  })
  if (!response.ok) {
    throw new Error("the inbox did not accept the request")
  }
  await recordCommunicationRequest(doctorId, new Date())
}

async function findPractice(office: Office, doctorId: string, name: string): Promise<PracticeHit | null> {
  const hits = await office.search(name)
  return hits.find((item) => item.practice === doctorId)
    ?? hits.find((item) => item.name === name)
    ?? hits[0]
    ?? null
}
