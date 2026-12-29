import { asc, eq } from "drizzle-orm"
import {
  applyAppointmentCommand,
  appointmentCloseDeadlineMs,
  appointmentOfferDeadlineMs,
  appointmentResponseDeadlineMs,
  appointmentSlotDurationMs,
  confirmedSlot,
  defaultDoctorsOfficeEmailNotifications,
  defaultDoctorsOfficeOnlineServices,
  defaultDoctorsOfficeTemporaryNotifications,
  emptyAppointmentCase,
  formatAppointmentRequestTitle,
  isAppointmentCommand,
  parseAppointmentInstant,
  slotEnd,
  toIsoDate,
  type AppLocale,
  type Appointment,
  type AppointmentCase,
  type AppointmentCommand,
  type AppointmentRequestStatus,
  type DoctorsOffice,
} from "@app-zum-doc/core/api"
import { fetchDirectoryOffice } from "@/lib/directory"
import { getDatabase } from "@/lib/database/client"
import { decodeJson, encodeJson } from "@/lib/database/json"
import {
  appointmentRequest,
  appointmentRequestSlots,
  requestMessages,
  storedRecords,
} from "@/lib/database/schema"

export type AppointmentMeta = {
  doctorsOfficeId: string
  profileId: string
  date: string
  time: string
  isEmergency: boolean
  note: string
}

export type StoredAppointmentEvent = {
  groupId: string
  sequenceNumber: number
  requestType: string
  requestId: string
  requestSequenceNumber: number
  command: unknown
}

export async function applyStoredAppointmentEvent(event: StoredAppointmentEvent): Promise<void> {
  if (event.requestType !== "appointment" || event.requestSequenceNumber <= 0) {
    return
  }
  if (!isAppointmentCommand(event.command) || event.command.t === "appt.conflict") {
    return
  }
  await rebuildAppointmentCase(event.requestId, event.groupId)
}

export async function rebuildAppointmentCase(requestId: string, groupId: string): Promise<AppointmentCase | null> {
  const events = await readAppointmentEvents(requestId)
  const accepted = events
    .filter((event) => event.requestSequenceNumber > 0)
    .filter((event) => isAppointmentCommand(event.command) && event.command.t !== "appt.conflict")
    .sort((left, right) => left.requestSequenceNumber - right.requestSequenceNumber)
  if (accepted.length === 0) {
    return null
  }
  let current = emptyAppointmentCase(requestId, groupId)
  for (const event of accepted) {
    if (!isAppointmentCommand(event.command)) {
      continue
    }
    const actor = actorOf(event.command)
    const applied = applyAppointmentCommand(current, event.command, actor, {
      now: rebuildNow(event.command, current),
      slotFree: () => true,
    })
    if (!applied.ok) {
      continue
    }
    current = {
      ...applied.next,
      requestSequenceNumber: event.requestSequenceNumber,
    }
  }
  if (current.status == null) {
    return null
  }
  await writeAppointmentCase(current)
  return current
}

export async function readAppointmentCases(): Promise<Appointment[]> {
  const database = await getDatabase()
  const rows = await database.select().from(appointmentRequest)
  const appointments: Appointment[] = []
  for (const row of rows) {
    const appointment = await appointmentFromRow(row.id)
    if (appointment != null) {
      appointments.push(appointment)
    }
  }
  return appointments
}

export async function readStoredAppointment(id: string): Promise<Appointment> {
  const appointment = await appointmentFromRow(id)
  if (appointment == null) {
    throw new Error("appointment was not found")
  }
  return appointment
}

export async function readAppointmentEvents(requestId: string): Promise<StoredAppointmentEvent[]> {
  const database = await getDatabase()
  const rows = await database
    .select()
    .from(requestMessages)
    .where(eq(requestMessages.requestId, requestId))
    .orderBy(asc(requestMessages.requestSequenceNumber), asc(requestMessages.sequenceNumber))
  return rows.map((row) => ({
    groupId: row.groupId,
    sequenceNumber: row.sequenceNumber,
    requestType: row.requestType,
    requestId: row.requestId,
    requestSequenceNumber: row.requestSequenceNumber,
    command: parseCommand(row.command),
  }))
}

export async function saveAppointmentMeta(requestId: string, meta: AppointmentMeta): Promise<void> {
  const database = await getDatabase()
  await database.insert(storedRecords).values({
    key: metaKey(requestId),
    value: encodeJson(meta),
  }).onConflictDoUpdate({
    target: storedRecords.key,
    set: { value: encodeJson(meta) },
  })
}

export function appointmentPick(date: string, time: string): { token: string, from: string, to: string } {
  const clock = padClock(time)
  const from = `${date}T${clock}:00`
  const start = parseAppointmentInstant(from)
  if (start == null) {
    throw new Error("appointment time is invalid")
  }
  const end = new Date(start + appointmentSlotDurationMs)
  return {
    token: `${date}-${clock}`,
    from,
    to: `${toIsoDate(end)}T${pad(end.getHours())}:${pad(end.getMinutes())}:00`,
  }
}

async function appointmentFromRow(id: string): Promise<Appointment | null> {
  const database = await getDatabase()
  const rows = await database.select().from(appointmentRequest).where(eq(appointmentRequest.id, id)).limit(1)
  const row = rows[0]
  if (row === undefined) {
    return null
  }
  const slots = await database
    .select()
    .from(appointmentRequestSlots)
    .where(eq(appointmentRequestSlots.appointmentRequestId, id))
  const events = await readAppointmentEvents(id)
  const request = events.find((event) => isAppointmentCommand(event.command) && event.command.t === "appt.request")
  const command = request != null && isAppointmentCommand(request.command) && request.command.t === "appt.request"
    ? request.command
    : null
  const meta = await readAppointmentMeta(id)
  const confirmed = slots.find((slot) => slot.id === row.appointmentSlotId) ?? slots[0]
  const start = confirmed?.start ?? Date.now()
  const date = meta?.date ?? toIsoDate(new Date(start))
  const time = meta?.time ?? `${pad(new Date(start).getHours())}:${pad(new Date(start).getMinutes())}`
  const office = await officeForMeta(meta, row.groupId)
  const locale: AppLocale = "en-US"
  return {
    id: row.id,
    kind: "appointment",
    title: formatAppointmentRequestTitle(date, time, locale),
    doctorsOffice: office,
    profileId: meta?.profileId ?? "",
    status: row.status as AppointmentRequestStatus,
    date,
    time,
    isEmergency: meta?.isEmergency ?? command?.kind === "emergency",
    note: meta?.note ?? command?.reason ?? "",
    groupId: row.groupId,
    requestSequenceNumber: row.requestSequenceNumber,
    appointmentSlotId: row.appointmentSlotId,
    slots: slots.map((slot) => ({
      id: slot.id,
      start: new Date(slot.start).toISOString(),
      duration: slot.duration,
    })),
  }
}

async function writeAppointmentCase(current: AppointmentCase): Promise<void> {
  const database = await getDatabase()
  await database.insert(appointmentRequest).values({
    id: current.id,
    groupId: current.groupId,
    requestSequenceNumber: current.requestSequenceNumber,
    status: current.status ?? "requested",
    appointmentSlotId: current.appointmentSlotId,
  }).onConflictDoUpdate({
    target: appointmentRequest.id,
    set: {
      groupId: current.groupId,
      requestSequenceNumber: current.requestSequenceNumber,
      status: current.status ?? "requested",
      appointmentSlotId: current.appointmentSlotId,
    },
  })
  await database.delete(appointmentRequestSlots).where(eq(appointmentRequestSlots.appointmentRequestId, current.id))
  for (const slot of current.slots) {
    await database.insert(appointmentRequestSlots).values({
      id: slot.id,
      appointmentRequestId: current.id,
      start: slot.start,
      duration: slot.duration,
    })
  }
}

async function readAppointmentMeta(requestId: string): Promise<AppointmentMeta | null> {
  const database = await getDatabase()
  const rows = await database.select().from(storedRecords).where(eq(storedRecords.key, metaKey(requestId))).limit(1)
  const row = rows[0]
  if (row === undefined) {
    return null
  }
  return decodeJson<AppointmentMeta>(row.value)
}

async function officeForMeta(meta: AppointmentMeta | null, groupId: string): Promise<DoctorsOffice> {
  if (meta != null && meta.doctorsOfficeId.length > 0) {
    try {
      return await fetchDirectoryOffice(meta.doctorsOfficeId)
    } catch {
      return fallbackOffice(meta.doctorsOfficeId)
    }
  }
  return fallbackOffice(groupId)
}

function metaKey(requestId: string): string {
  return `appointment-meta:${requestId}`
}

function fallbackOffice(groupId: string): DoctorsOffice {
  return {
    id: groupId,
    name: "",
    specializationIds: [],
    openingHours: {
      monday: [],
      tuesday: [],
      wednesday: [],
      thursday: [],
      friday: [],
      saturday: [],
      sunday: [],
    },
    openingHoursNote: "",
    address: {
      country: "",
      city: "",
      postalCode: "",
      street: "",
      streetNumber: 0,
    },
    onlineServices: defaultDoctorsOfficeOnlineServices(),
    emailNotifications: defaultDoctorsOfficeEmailNotifications(),
    temporaryNotifications: defaultDoctorsOfficeTemporaryNotifications(),
    services: [],
    offers: [],
    doctors: [],
  }
}

function actorOf(command: AppointmentCommand): "patient" | "practice" | "timer" {
  if (
    command.t === "appt.request"
    || command.t === "appt.accept"
    || command.t === "appt.reject"
    || command.t === "appt.reschedule"
  ) {
    return "patient"
  }
  if (command.t === "appt.elapse" || command.t === "appt.close" || command.t === "appt.expire") {
    return "timer"
  }
  if (command.t === "appt.cancel") {
    return "patient"
  }
  return "practice"
}

function rebuildNow(command: AppointmentCommand, current: AppointmentCase): number {
  const now = Date.now()
  const slot = confirmedSlot(current)
  if (command.t === "appt.elapse" && slot != null) {
    return Math.max(now, slotEnd(slot))
  }
  if (
    (command.t === "appt.complete" || command.t === "appt.no_show")
    && current.status === "confirmed"
    && slot != null
  ) {
    return Math.max(now, slot.start)
  }
  if (command.t === "appt.close") {
    return Math.max(now, (current.elapsedAt ?? current.lastEventAt) + appointmentCloseDeadlineMs)
  }
  if (command.t === "appt.expire") {
    if (current.status === "offered") {
      return Math.max(now, current.offerExpiresAt ?? current.lastEventAt + appointmentOfferDeadlineMs)
    }
    return Math.max(now, current.lastEventAt + appointmentResponseDeadlineMs)
  }
  if (command.t === "appt.accept" && current.offerExpiresAt != null) {
    return Math.min(now, current.offerExpiresAt - 1)
  }
  return now
}

function parseCommand(value: string): unknown {
  try {
    return JSON.parse(value) as unknown
  } catch {
    return null
  }
}

function pad(value: number): string {
  return String(value).padStart(2, "0")
}

function padClock(time: string): string {
  const [hours, minutes] = time.split(":")
  return `${pad(Number(hours))}:${pad(Number(minutes ?? 0))}`
}
