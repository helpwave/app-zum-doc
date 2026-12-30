import type { PatientProfile } from './patientProfile'

export type IdentificationPersonalInformation = {
  firstName: string,
  lastName: string,
  birthDate: Date,
}

export type Identification = {
  personalInformation?: IdentificationPersonalInformation,
  patientCode?: string,
}

export type IdentificationQrType = 'simple' | 'identified'

export type SimpleIdentificationQrPayload = {
  type: 'simple',
  doctorId: string,
}

export type IdentifiedIdentificationQrPayload = {
  type: 'identified',
  doctorId: string,
  patientCode: string,
}

export type IdentificationQrPayload =
  | SimpleIdentificationQrPayload
  | IdentifiedIdentificationQrPayload

export type IdentificationCodeDuration = '15min' | '6h' | '1day'

export type PatientIdentificationCode = {
  code: string,
  expiresAt: Date,
  doctorId: string,
}

export function hasPersonalInformation(
  value: IdentificationPersonalInformation | undefined
): value is IdentificationPersonalInformation {
  if (value == null) {
    return false
  }
  return value.firstName.trim().length > 0
    && value.lastName.trim().length > 0
    && !Number.isNaN(value.birthDate.getTime())
}

export function hasPatientCode(value: string | undefined): value is string {
  return value != null && value.trim().length > 0
}

export function hasIdentification(identification: Identification | undefined): boolean {
  if (identification == null) {
    return false
  }
  return hasPersonalInformation(identification.personalInformation)
    || hasPatientCode(identification.patientCode)
}

export function identificationFromProfile(
  profile: Pick<PatientProfile, 'firstName' | 'lastName' | 'dateOfBirth'>,
  patientCode?: string
): Identification {
  const identification: Identification = {
    personalInformation: {
      firstName: profile.firstName.trim(),
      lastName: profile.lastName.trim(),
      birthDate: profile.dateOfBirth,
    },
  }
  if (hasPatientCode(patientCode)) {
    identification.patientCode = patientCode.trim()
  }
  return identification
}

export function identificationFromPatient(
  patient: Pick<PatientProfile, 'firstName' | 'lastName' | 'dateOfBirth'>
): Identification {
  return {
    personalInformation: {
      firstName: patient.firstName,
      lastName: patient.lastName,
      birthDate: patient.dateOfBirth,
    },
  }
}

export function parseIdentificationQr(value: string): IdentificationQrPayload | null {
  try {
    const parsed: unknown = JSON.parse(value)
    if (parsed == null || typeof parsed !== 'object') {
      return null
    }
    const record = parsed as Record<string, unknown>
    const doctorId = typeof record.doctorId === 'string' ? record.doctorId.trim() : ''
    if (doctorId.length === 0) {
      return null
    }
    if (record.type === 'simple') {
      return { type: 'simple', doctorId }
    }
    if (record.type !== 'identified') {
      return null
    }
    const patientCode = typeof record.patientCode === 'string' ? record.patientCode.trim() : ''
    if (patientCode.length === 0) {
      return null
    }
    return { type: 'identified', doctorId, patientCode }
  } catch {
    return null
  }
}

export function encodeIdentificationQr(payload: IdentificationQrPayload): string {
  if (payload.type === 'simple') {
    return JSON.stringify({
      type: payload.type,
      doctorId: payload.doctorId,
    })
  }
  return JSON.stringify({
    type: payload.type,
    doctorId: payload.doctorId,
    patientCode: payload.patientCode,
  })
}

export function namesMatchIdentification(
  patient: Pick<PatientProfile, 'firstName' | 'lastName'>,
  personalInformation: IdentificationPersonalInformation | undefined
): boolean {
  if (!hasPersonalInformation(personalInformation)) {
    return false
  }
  const firstName = personalInformation.firstName.trim().toLocaleLowerCase()
  const lastName = personalInformation.lastName.trim().toLocaleLowerCase()
  const patientFirst = patient.firstName.trim().toLocaleLowerCase()
  const patientLast = patient.lastName.trim().toLocaleLowerCase()
  return patientFirst.includes(firstName)
    || patientLast.includes(firstName)
    || patientFirst.includes(lastName)
    || patientLast.includes(lastName)
}

export function suggestedPatientsForIdentification<T extends Pick<PatientProfile, 'id' | 'firstName' | 'lastName'>>(
  patients: T[],
  personalInformation: IdentificationPersonalInformation | undefined,
  limit = 5
): T[] {
  if (!hasPersonalInformation(personalInformation)) {
    return []
  }
  const firstName = personalInformation.firstName.trim().toLocaleLowerCase()
  const lastName = personalInformation.lastName.trim().toLocaleLowerCase()
  return patients
    .filter((patient) => namesMatchIdentification(patient, personalInformation))
    .sort((left, right) => suggestionScore(right, firstName, lastName) - suggestionScore(left, firstName, lastName))
    .slice(0, limit)
}

function suggestionScore(
  patient: Pick<PatientProfile, 'firstName' | 'lastName'>,
  firstName: string,
  lastName: string
): number {
  const patientFirst = patient.firstName.trim().toLocaleLowerCase()
  const patientLast = patient.lastName.trim().toLocaleLowerCase()
  let score = 0
  if (patientFirst === firstName) {
    score += 4
  }
  if (patientLast === lastName) {
    score += 4
  }
  if (patientFirst === lastName) {
    score += 2
  }
  if (patientLast === firstName) {
    score += 2
  }
  return score
}
