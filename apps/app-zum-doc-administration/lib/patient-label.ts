import {
  patientProfileFullName,
  type PatientProfileSummary
} from '@app-zum-doc/core/api'
import type { useAdministrationTranslation } from '@/i18n/useAdministrationTranslation'

type Translate = ReturnType<typeof useAdministrationTranslation>

export function practicePatientLabel(
  patient: PatientProfileSummary,
  t: Translate
): string {
  const name = patientProfileFullName(patient).trim()
  if (patient.id.trim().length === 0 && (name.length === 0 || name === 'Unknown patient')) {
    return t('unknownPatient')
  }
  if (name.length === 0) {
    return t('unknownPatient')
  }
  return name
}
