import { desc, eq } from "drizzle-orm"
import type {
  AppLocale,
  Appointment,
  CreateAppointmentInput,
  CreatePrescriptionInput,
  CreateReferralInput,
  DoctorsOffice,
  HomeSummary,
  Medication,
  PatientProfile,
  PatientProfileSummary,
  PatientRequestMessage,
  PatientRequestStatus,
  Prescription,
  Referral,
  RequestBase,
} from "@app-zum-doc/core/api"
import {
  formatAppointmentRequestTitle,
  formatPrescriptionRequestTitle,
  formatReferralRequestTitle,
  toPatientProfileSummary,
} from "@app-zum-doc/core/api"
import { sendAppointmentAction, sendAppointmentRequest } from "@/lib/appointments/commands"
import { readAppointmentCases, readStoredAppointment } from "@/lib/database/appointments"
import { fetchDirectoryOffice } from "@/lib/directory"
import { getDatabase } from "@/lib/database/client"
import { decodeJson, encodeJson } from "@/lib/database/json"
import {
  patientMedications,
  patientProfiles,
  patientRequests,
  savedDoctors,
} from "@/lib/database/schema"

const profileId = "local-profile"

type StoredRequest = {
  id: string,
  status: PatientRequestStatus,
  title: string,
  office: DoctorsOffice,
  message: PatientRequestMessage,
}

function localId(): string {
  return `${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 10)}`
}

function emptyProfile(): PatientProfile {
  return {
    id: profileId,
    firstName: "",
    lastName: "",
    dateOfBirth: new Date("1990-01-01T00:00:00.000Z"),
    email: "",
    phone: "",
    insurance: {
      insuranceProviderId: "",
      insuranceNumber: "",
    },
    medicationList: [],
  }
}

export async function readPatientProfile(): Promise<PatientProfile> {
  const database = await getDatabase()
  const rows = await database.select().from(patientProfiles).where(eq(patientProfiles.id, profileId)).limit(1)
  const medications = await readMedications()
  const row = rows[0]
  if (row === undefined) {
    const created = { ...emptyProfile(), medicationList: medications }
    await database.insert(patientProfiles).values({ id: profileId, body: encodeJson(created) })
    return created
  }
  const profile = decodeJson<PatientProfile>(row.body)
  return { ...profile, medicationList: medications }
}

export async function savePatientProfile(profile: PatientProfile): Promise<PatientProfile> {
  const database = await getDatabase()
  const stored = { ...profile, id: profileId }
  await database
    .insert(patientProfiles)
    .values({ id: profileId, body: encodeJson(stored) })
    .onConflictDoUpdate({
      target: patientProfiles.id,
      set: { body: encodeJson(stored) },
    })
  return readPatientProfile()
}

export async function readPatientProfiles(): Promise<PatientProfileSummary[]> {
  return [toPatientProfileSummary(await readPatientProfile())]
}

export async function readPatientProfileById(id: string): Promise<PatientProfile> {
  const profile = await readPatientProfile()
  if (profile.id !== id) {
    throw new Error("profile was not found")
  }
  return profile
}

export async function readMedications(): Promise<Medication[]> {
  const database = await getDatabase()
  const rows = await database.select().from(patientMedications)
  return rows.map((row) => decodeJson<Medication>(row.body))
}

export async function addMedication(input: {
  catalogId: string,
  name: string,
  size: Medication["size"],
  ingredient: Medication["ingredient"],
}): Promise<Medication[]> {
  const database = await getDatabase()
  const medication: Medication = {
    id: localId(),
    name: input.name,
    size: input.size,
    ingredient: input.ingredient,
  }
  await database.insert(patientMedications).values({
    id: medication.id,
    body: encodeJson(medication),
  })
  return readMedications()
}

export async function removeMedication(medicationId: string): Promise<Medication[]> {
  const database = await getDatabase()
  await database.delete(patientMedications).where(eq(patientMedications.id, medicationId))
  return readMedications()
}

export async function readSavedDoctorIds(): Promise<string[]> {
  const database = await getDatabase()
  const rows = await database.select().from(savedDoctors)
  return rows.map((row) => row.id)
}

export async function addSavedDoctor(doctorsOfficeId: string): Promise<{ doctorIds: string[] }> {
  const database = await getDatabase()
  await database.insert(savedDoctors).values({ id: doctorsOfficeId }).onConflictDoNothing()
  return { doctorIds: await readSavedDoctorIds() }
}

export async function removeSavedDoctor(doctorsOfficeId: string): Promise<{ doctorIds: string[] }> {
  const database = await getDatabase()
  await database.delete(savedDoctors).where(eq(savedDoctors.id, doctorsOfficeId))
  return { doctorIds: await readSavedDoctorIds() }
}

async function readStoredRequests(): Promise<StoredRequest[]> {
  const database = await getDatabase()
  const rows = await database.select().from(patientRequests).orderBy(desc(patientRequests.createdAt))
  return rows
    .map((row) => decodeJson<StoredRequest>(row.body))
    .filter((stored) => stored.message.kind !== "appointment")
}

function requestBase(stored: StoredRequest): RequestBase {
  return {
    id: stored.id,
    kind: stored.message.kind,
    title: stored.title,
    doctorsOffice: stored.office,
    profileId: stored.message.request.profileId,
    status: stored.status,
  }
}

function asAppointment(stored: StoredRequest): Appointment {
  if (stored.message.kind !== "appointment") {
    throw new Error("appointment was not stored")
  }
  return {
    ...requestBase(stored),
    kind: "appointment",
    date: stored.message.request.date,
    time: stored.message.request.time,
    isEmergency: stored.message.request.isEmergency,
    note: stored.message.request.note,
  }
}

function asPrescription(stored: StoredRequest): Prescription {
  if (stored.message.kind !== "prescription") {
    throw new Error("prescription was not stored")
  }
  return {
    ...requestBase(stored),
    kind: "prescription",
    shipByMail: stored.message.request.shipByMail,
    note: stored.message.request.note,
    medications: stored.message.request.medications.map((item, index) => ({
      id: `${stored.id}-${index}`,
      name: item.name,
      size: item.size,
      ingredient: [],
    })),
  }
}

function asReferral(stored: StoredRequest): Referral {
  if (stored.message.kind !== "referral") {
    throw new Error("referral was not stored")
  }
  return {
    ...requestBase(stored),
    kind: "referral",
    specialization: stored.message.request.specialization,
    reason: stored.message.request.reason,
  }
}

function asRequest(stored: StoredRequest): Appointment | Prescription | Referral {
  if (stored.message.kind === "appointment") {
    return asAppointment(stored)
  }
  if (stored.message.kind === "prescription") {
    return asPrescription(stored)
  }
  return asReferral(stored)
}

export async function readHomeSummary(): Promise<HomeSummary> {
  const requests = await readStoredRequests()
  const appointments = await readAppointmentCases()
  return {
    myDoctors: [],
    recentRequests: [...appointments, ...requests.map(asRequest)],
  }
}

async function insertRequest(
  message: PatientRequestMessage,
  locale: AppLocale,
  status: PatientRequestStatus,
): Promise<StoredRequest> {
  const office = await fetchDirectoryOffice(message.request.doctorsOfficeId)
  const id = localId()
  const title = message.kind === "appointment"
    ? formatAppointmentRequestTitle(message.request.date, message.request.time, locale)
    : message.kind === "prescription"
      ? formatPrescriptionRequestTitle(message.request.medications.map((item) => item.name))
      : formatReferralRequestTitle(message.request.specialization)
  const stored: StoredRequest = { id, status, title, office, message }
  const database = await getDatabase()
  await database.insert(patientRequests).values({
    id,
    kind: message.kind,
    body: encodeJson(stored),
    createdAt: Date.now(),
  })
  return stored
}

export async function createAppointmentRecord(
  input: CreateAppointmentInput,
  _locale: AppLocale,
): Promise<Appointment> {
  return sendAppointmentRequest(input)
}

export async function createPrescriptionRecord(
  input: CreatePrescriptionInput,
  locale: AppLocale,
): Promise<Prescription> {
  const stored = await insertRequest({ kind: "prescription", request: input }, locale, "inProgress")
  return asPrescription(stored)
}

export async function createReferralRecord(
  input: CreateReferralInput,
  locale: AppLocale,
): Promise<Referral> {
  const stored = await insertRequest({ kind: "referral", request: input }, locale, "inProgress")
  return asReferral(stored)
}

async function readRequest(id: string): Promise<StoredRequest> {
  const database = await getDatabase()
  const rows = await database.select().from(patientRequests).where(eq(patientRequests.id, id)).limit(1)
  const row = rows[0]
  if (row === undefined) {
    throw new Error("request was not found")
  }
  return decodeJson<StoredRequest>(row.body)
}

export async function readAppointment(id: string): Promise<Appointment> {
  return readStoredAppointment(id)
}

export async function readPrescription(id: string): Promise<Prescription> {
  return asPrescription(await readRequest(id))
}

export async function readReferral(id: string): Promise<Referral> {
  return asReferral(await readRequest(id))
}

async function cancelRequest(id: string): Promise<StoredRequest> {
  const stored = await readRequest(id)
  const next: StoredRequest = { ...stored, status: "cancelled" }
  const database = await getDatabase()
  await database.update(patientRequests).set({ body: encodeJson(next) }).where(eq(patientRequests.id, id))
  return next
}

export async function cancelAppointmentRecord(id: string): Promise<Appointment> {
  const appointment = await readStoredAppointment(id)
  return sendAppointmentAction(appointment, { t: "appt.cancel" })
}

export async function cancelPrescriptionRecord(id: string): Promise<Prescription> {
  return asPrescription(await cancelRequest(id))
}

export async function cancelReferralRecord(id: string): Promise<Referral> {
  return asReferral(await cancelRequest(id))
}
