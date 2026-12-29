import { isAppointmentCommand, type Appointment, type AppointmentCommand, type CreateAppointmentInput } from "@app-zum-doc/core/api"
import { appointmentPick, readAppointmentEvents, readStoredAppointment, saveAppointmentMeta } from "@/lib/database/appointments"
import { getMessageManager, practiceGroupId } from "@/lib/mls/message-manager"
import { fetchDirectoryOffice } from "@/lib/directory"

export async function sendAppointmentRequest(input: CreateAppointmentInput): Promise<Appointment> {
  const office = await fetchDirectoryOffice(input.doctorsOfficeId)
  const groupId = await practiceGroupId(office.id, office.name)
  if (groupId == null || groupId.length === 0) {
    throw new Error("communication permission is required")
  }
  const requestId = newRequestId()
  const pick = appointmentPick(input.date, input.time)
  await saveAppointmentMeta(requestId, {
    doctorsOfficeId: input.doctorsOfficeId,
    profileId: input.profileId,
    date: input.date,
    time: input.time,
    isEmergency: input.isEmergency,
    note: input.note,
  })
  await sendAppointmentCommand(groupId, requestId, 0, {
    t: "appt.request",
    reason: input.note.trim().length > 0 ? input.note : "Appointment request",
    kind: input.isEmergency ? "emergency" : "checkup",
    pick,
  })
  return waitForAppointment(requestId)
}

export async function sendAppointmentAction(
  appointment: Appointment,
  command: AppointmentCommand,
): Promise<Appointment> {
  if (appointment.groupId == null || appointment.requestSequenceNumber == null) {
    throw new Error("appointment chat is missing")
  }
  await sendAppointmentCommand(
    appointment.groupId,
    appointment.id,
    appointment.requestSequenceNumber,
    command,
  )
  return waitForAppointment(appointment.id, appointment.requestSequenceNumber)
}

async function sendAppointmentCommand(
  groupId: string,
  requestId: string,
  requestSequenceNumber: number,
  command: AppointmentCommand,
): Promise<void> {
  const manager = await getMessageManager()
  await manager.getGroup(groupId).sendRequest({
    requestType: "appointment",
    requestId,
    requestSequenceNumber,
    command,
  })
}

async function waitForAppointment(requestId: string, previousSequence = 0): Promise<Appointment> {
  for (let attempt = 0; attempt < 20; attempt += 1) {
    try {
      const appointment = await readStoredAppointment(requestId)
      if ((appointment.requestSequenceNumber ?? 0) > previousSequence) {
        return appointment
      }
    } catch {
      await delay(250)
      continue
    }
    await delay(250)
  }
  const conflict = await readAppointmentConflict(requestId)
  if (conflict != null) {
    throw new Error(conflict)
  }
  const appointment = await readStoredAppointment(requestId)
  if ((appointment.requestSequenceNumber ?? 0) > previousSequence) {
    return appointment
  }
  throw new Error("appointment was not updated")
}

async function readAppointmentConflict(requestId: string): Promise<string | null> {
  const events = await readAppointmentEvents(requestId)
  for (const event of [...events].reverse()) {
    if (isAppointmentCommand(event.command) && event.command.t === "appt.conflict") {
      return event.command.reason
    }
  }
  return null
}

function newRequestId(): string {
  if (typeof crypto !== "undefined" && typeof crypto.randomUUID === "function") {
    return crypto.randomUUID()
  }
  return `${Date.now().toString(16)}-${Math.random().toString(16).slice(2, 10)}`
}

function delay(ms: number): Promise<void> {
  return new Promise((resolve) => {
    setTimeout(resolve, ms)
  })
}
