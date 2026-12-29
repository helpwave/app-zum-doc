import {
  formatAppointmentRequestTitle,
  formatPrescriptionRequestTitle,
  formatReferralRequestTitle,
  isPracticeAppointment,
  isPracticeChat,
  isPracticePrescription,
  type AppLocale,
  type PracticeRequest
} from '@app-zum-doc/core/api'
import type { useAdministrationTranslation } from '@/i18n/useAdministrationTranslation'
import { specializationLabel } from '@/lib/specializations'

type Translate = ReturnType<typeof useAdministrationTranslation>

export function practiceRequestTitle(
  request: PracticeRequest,
  t: Translate,
  locale: AppLocale
): string {
  if (isPracticeChat(request) || request.title === 'chatRequest') {
    return t('chatRequest')
  }
  if (isPracticeAppointment(request)) {
    return formatAppointmentRequestTitle(request.date, request.time, locale)
  }
  if (isPracticePrescription(request)) {
    return formatPrescriptionRequestTitle(request.medications.map((medication) => medication.name))
  }
  return formatReferralRequestTitle(
    specializationLabel(request.specialization, request.specialization, t)
  )
}
