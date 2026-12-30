import type {
  CompletePracticeOnboardingInput,
  ConversationPreview,
  CreatePracticePatientInput,
  DoctorsOffice,
  Message,
  PatientRequestStatus,
  PatientRequestType,
  PracticeMyData,
  PracticeOnboardingStatus,
  PracticeOverview,
  PracticePatient,
  PracticeRequest,
  SearchSpecialization,
  UpdateDoctorsOfficeInput,
  IdentificationCodeDuration,
  PatientIdentificationCode,
} from "@app-zum-doc/core/api"

type PortalDate = {
  $date: string,
}

type PortalSuccess<T> = {
  data: T,
}

type PortalFailure = {
  error: string,
}

function isPortalDate(value: unknown): value is PortalDate {
  if (value == null || typeof value !== "object") {
    return false
  }
  const record = value as Record<string, unknown>
  return Object.keys(record).length === 1 && typeof record["$date"] === "string"
}

function serializePortalJson(value: unknown): string {
  return JSON.stringify(value, function replacer(
    this: Record<string, unknown>,
    key: string,
    nested: unknown,
  ) {
    const raw = this[key]
    if (raw instanceof Date) {
      const tagged: PortalDate = { $date: raw.toISOString() }
      return tagged
    }
    return nested
  })
}

function parsePortalJson<T>(text: string): T {
  return JSON.parse(text, (_key, value: unknown) => {
    if (!isPortalDate(value)) {
      return value
    }
    return new Date(value.$date)
  }) as T
}

function isSuccess<T>(body: PortalSuccess<T> | PortalFailure): body is PortalSuccess<T> {
  return !("error" in body)
}

async function callPortal<T>(baseUrl: string, method: string, args: unknown[]): Promise<T> {
  const normalized = baseUrl.endsWith("/") ? baseUrl : `${baseUrl}/`
  const endpoint = new URL("v1/call", normalized)
  let response: Response
  try {
    response = await fetch(endpoint, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: serializePortalJson({ method, args }),
    })
  } catch {
    throw new Error("Praxisportal ist nicht erreichbar.")
  }
  let body: PortalSuccess<T> | PortalFailure
  try {
    body = parsePortalJson<PortalSuccess<T> | PortalFailure>(await response.text())
  } catch {
    throw new Error("Praxisportal-Anfrage fehlgeschlagen.")
  }
  if (!response.ok || !isSuccess(body)) {
    const message = "error" in body ? body.error : "Praxisportal-Anfrage fehlgeschlagen."
    throw new Error(message)
  }
  return body.data
}

export function fetchPracticeOverview(
  baseUrl: string,
  input: { officeId: string },
): Promise<PracticeOverview> {
  return callPortal(baseUrl, "fetchPracticeOverview", [input])
}

export function fetchPracticePatients(baseUrl: string): Promise<PracticePatient[]> {
  return callPortal(baseUrl, "fetchPracticePatients", [])
}

export function createPracticePatient(
  baseUrl: string,
  input: CreatePracticePatientInput,
): Promise<PracticePatient> {
  return callPortal(baseUrl, "createPracticePatient", [input])
}

export function createPatientIdentificationCode(
  baseUrl: string,
  input: { profileId: string, duration: IdentificationCodeDuration },
): Promise<PatientIdentificationCode> {
  return callPortal(baseUrl, "createPatientIdentificationCode", [input])
}

export function deletePracticePatient(baseUrl: string, profileId: string): Promise<void> {
  return callPortal(baseUrl, "deletePracticePatient", [profileId])
}

export function setPracticePatientBlocked(
  baseUrl: string,
  input: { profileId: string, blocked: boolean },
): Promise<PracticePatient> {
  return callPortal(baseUrl, "setPracticePatientBlocked", [input])
}

export function fetchPracticeRequests(
  baseUrl: string,
  input: {
    officeId: string,
    kind?: PatientRequestType,
    status?: PatientRequestStatus,
  },
): Promise<PracticeRequest[]> {
  return callPortal(baseUrl, "fetchPracticeRequests", [input])
}

export function fetchPracticeRequest(
  baseUrl: string,
  input: { id: string },
): Promise<PracticeRequest> {
  return callPortal(baseUrl, "fetchPracticeRequest", [input])
}

export function applyAppointmentCommand(
  baseUrl: string,
  input: {
    id?: string,
    groupId?: string,
    requestSequenceNumber?: number,
    command: unknown,
  },
): Promise<PracticeRequest> {
  return callPortal(baseUrl, "applyAppointmentCommand", [input])
}

export function updatePatientRequestStatus(
  baseUrl: string,
  input: {
    id: string,
    kind: PatientRequestType,
    status: PatientRequestStatus,
    profileId?: string,
  },
): Promise<PracticeRequest> {
  return callPortal(baseUrl, "updatePatientRequestStatus", [input])
}

export function fetchDoctorsOffice(
  baseUrl: string,
  input: { id: string },
): Promise<DoctorsOffice> {
  return callPortal(baseUrl, "fetchDoctorsOffice", [input])
}

export function updateDoctorsOffice(
  baseUrl: string,
  input: { officeId: string, input: UpdateDoctorsOfficeInput },
): Promise<DoctorsOffice> {
  return callPortal(baseUrl, "updateDoctorsOffice", [input])
}

export function fetchSpecializations(
  baseUrl: string,
  input: { search: string },
): Promise<SearchSpecialization[]> {
  return callPortal(baseUrl, "fetchSpecializations", [input])
}

export function fetchPracticeOnboardingStatus(baseUrl: string): Promise<PracticeOnboardingStatus> {
  return callPortal(baseUrl, "fetchPracticeOnboardingStatus", [])
}

export function fetchPracticeMyData(baseUrl: string): Promise<PracticeMyData> {
  return callPortal(baseUrl, "fetchPracticeMyData", [])
}

export function completePracticeOnboarding(
  baseUrl: string,
  input: { input: CompletePracticeOnboardingInput },
): Promise<DoctorsOffice> {
  return callPortal(baseUrl, "completePracticeOnboarding", [input])
}

export function fetchPracticeConversations(baseUrl: string): Promise<ConversationPreview[]> {
  return callPortal(baseUrl, "fetchPracticeConversations", [])
}

export function fetchPracticeConversation(
  baseUrl: string,
  input: { conversationId: string },
): Promise<ConversationPreview> {
  return callPortal(baseUrl, "fetchPracticeConversation", [input])
}

export function fetchPracticeMessages(
  baseUrl: string,
  input: { conversationId: string },
): Promise<Message[]> {
  return callPortal(baseUrl, "fetchPracticeMessages", [input])
}

export function markPracticeConversationRead(
  baseUrl: string,
  conversationId: string,
): Promise<ConversationPreview[]> {
  return callPortal(baseUrl, "markPracticeConversationRead", [conversationId])
}

export function sendPracticeMessage(
  baseUrl: string,
  conversationId: string,
  body: string,
): Promise<Message[]> {
  return callPortal(baseUrl, "sendPracticeMessage", [conversationId, body])
}
