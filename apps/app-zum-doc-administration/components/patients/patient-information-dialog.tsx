import { Dialog } from '@helpwave/hightide'
import {
  patientProfileFullName,
  type AppLocale,
  type PracticePatient
} from '@app-zum-doc/core/api'
import { PatientDetailPanel } from '@/components/patients/patient-detail-panel'
import { useAdministrationTranslation } from '@/i18n/useAdministrationTranslation'

export function PatientInformationDialog({
  patient,
  locale,
  isOpen,
  onClose,
}: {
  patient: PracticePatient | undefined,
  locale: AppLocale,
  isOpen: boolean,
  onClose: () => void,
}) {
  const t = useAdministrationTranslation()

  return (
    <Dialog
      isOpen={isOpen && patient != null}
      isModal
      className="patient-information-dialog w-full max-w-lg"
      titleElement={patient ? patientProfileFullName(patient) : t('patientInformation')}
      description=""
      onClose={onClose}
    >
      {patient && (
        <PatientDetailPanel
          patient={patient}
          locale={locale}
          showIdentificationCode
        />
      )}
    </Dialog>
  )
}
