import { useEffect, useState } from 'react'
import { Ban, CircleCheck, QrCode, Trash2 } from 'lucide-react'
import {
  Button,
  Chip,
  ConfirmDialog,
  Select,
  TabList,
  TabPanel,
  TabSwitcher
} from '@helpwave/hightide'
import {
  findInsuranceCompany,
  formatPatientDateLong,
  formatPatientDateOfBirth,
  formatPatientDateTimeLong,
  patientAgeYears,
  patientProfileFullName,
  type AppLocale,
  type IdentificationCodeDuration,
  type PatientIdentificationCode,
  type PracticePatient
} from '@app-zum-doc/core/api'
import { useCreatePatientIdentificationCode } from '@/hooks'
import { IdentificationQr } from '@/components/patients/identification-qr'
import { useAdministrationTranslation } from '@/i18n/useAdministrationTranslation'

const identificationDurations: IdentificationCodeDuration[] = ['15min', '6h', '1day']

function durationLabel(
  duration: IdentificationCodeDuration
): 'identificationDuration15min' | 'identificationDuration6h' | 'identificationDuration1day' {
  if (duration === '6h') {
    return 'identificationDuration6h'
  }
  if (duration === '1day') {
    return 'identificationDuration1day'
  }
  return 'identificationDuration15min'
}

export function PatientDetailPanel({
  patient,
  locale,
  onDelete,
  onToggleBlocked,
  isDeleting = false,
  isBlocking = false,
  showIdentificationCode = false,
}: {
  patient: PracticePatient,
  locale: AppLocale,
  onDelete?: () => void,
  onToggleBlocked?: () => void,
  isDeleting?: boolean,
  isBlocking?: boolean,
  showIdentificationCode?: boolean,
}) {
  const t = useAdministrationTranslation()
  const company = findInsuranceCompany(patient.insurance.insuranceProviderId)
  const age = patientAgeYears(patient.dateOfBirth)
  const name = patientProfileFullName(patient)
  const createCode = useCreatePatientIdentificationCode()
  const [duration, setDuration] = useState<IdentificationCodeDuration>('15min')
  const [createdCode, setCreatedCode] = useState<PatientIdentificationCode | null>(null)

  useEffect(() => {
    setCreatedCode(null)
  }, [patient.id])

  return (
    <aside className="patient-detail-panel">
      <div className="flex-col-1">
        <h2 className="typography-title-md text-primary">{name}</h2>
        <span className="text-description">
          {t('patientNumber', { number: patient.insurance.insuranceNumber })}
        </span>
        {patient.blocked && (
          <Chip size="xs" color="negative" coloringStyle="tonal">
            {t('patientBlocked')}
          </Chip>
        )}
      </div>

      <TabSwitcher>
        <TabList className="w-full"/>
        <TabPanel label={t('patientInformation')} initiallyActive className="min-h-80 max-h-80">
          <dl className="patient-detail-fields">
            <div className="patient-detail-field">
              <dt>{t('patientColumnDateOfBirth')}</dt>
              <dd>
                {formatPatientDateOfBirth(patient.dateOfBirth, locale)}
                {' '}
                {t('patientAge', { age: String(age) })}
              </dd>
            </div>
            <div className="patient-detail-field">
              <dt>{t('patientColumnLastVisit')}</dt>
              <dd>{formatPatientDateLong(patient.lastVisit, locale)}</dd>
            </div>
            <div className="patient-detail-field">
              <dt>{t('insuranceCompany')}</dt>
              <dd>{company?.name ?? patient.insurance.insuranceProviderId}</dd>
            </div>
            {company && (
              <div className="patient-detail-field">
                <dt>{t('insuranceType')}</dt>
                <dd>
                  {company.type === 'private'
                    ? t('insurancePrivate')
                    : t('insurancePublic')}
                </dd>
              </div>
            )}
            <div className="patient-detail-field">
              <dt>{t('insuranceCard')}</dt>
              <dd>
                <Chip
                  size="xs"
                  color={patient.insuranceCardCurrent ? 'positive' : 'warning'}
                  coloringStyle="tonal"
                >
                  <CircleCheck className="size-3.5" />
                  {patient.insuranceCardCurrent
                    ? t('insuranceCardCurrent')
                    : t('insuranceCardExpired')}
                </Chip>
              </dd>
            </div>
            <div className="patient-detail-field">
              <dt>{t('lastChanged')}</dt>
              <dd>
                <span className="block">{patient.lastChangedBy}</span>
                <span className="text-description">
                  {formatPatientDateTimeLong(patient.lastChangedAt, locale)}
                </span>
              </dd>
            </div>
          </dl>
        </TabPanel>
        <TabPanel label={t('patientPrescriptions')} className="min-h-80 max-h-80">
          {patient.medicationList.length === 0 ? (
            <p className="text-description">{t('noPatientMedications')}</p>
          ) : (
            <ul className="flex-col-2">
              {patient.medicationList.map((medication) => (
                <li key={medication.id} className="flex-row-2 justify-between">
                  <span>{medication.name}</span>
                  <span className="text-description">{medication.size.toUpperCase()}</span>
                </li>
              ))}
            </ul>
          )}
        </TabPanel>
      </TabSwitcher>
      {showIdentificationCode && (
        <div className="flex-col-3 mt-6">
          <h3 className="typography-title-sm text-primary">{t('identificationCode')}</h3>
          <Select
            value={duration}
            onValueChange={(next) => {
              if (next === '15min' || next === '6h' || next === '1day') {
                setDuration(next)
              }
            }}
          >
            {identificationDurations.map((value) => (
              <Select.Option
                key={value}
                value={value}
                label={t(durationLabel(value))}
              />
            ))}
          </Select>
          <Button
            color="primary"
            className="self-start !min-w-0"
            isProcessing={createCode.isPending}
            disabled={patient.blocked}
            onClick={() => {
              createCode.mutate({
                profileId: patient.id,
                duration,
              }, {
                onSuccess: (code) => {
                  setCreatedCode(code)
                },
              })
            }}
          >
            <QrCode className="size-4" />
            {t('createIdentificationCode')}
          </Button>
          {createdCode && (
            <div className="flex-col-2">
              <p className="typography-title-sm">{createdCode.code}</p>
              <p className="text-description">
                {t('identificationCodeExpires', {
                  time: formatPatientDateTimeLong(createdCode.expiresAt, locale),
                })}
              </p>
              <IdentificationQr
                doctorId={createdCode.doctorId}
                patientCode={createdCode.code}
                label={t('identificationQr')}
              />
            </div>
          )}
        </div>
      )}
      {onDelete && onToggleBlocked && (
        <div className="flex-row-2 flex-wrap mt-6">
          <Button
            color="negative"
            coloringStyle="text"
            className="self-start !min-w-0"
            onClick={onDelete}
            disabled={isDeleting}
          >
            <Trash2 className="size-4" />
            {t('deletePatient')}
          </Button>
          <Button
            color="negative"
            coloringStyle="text"
            className="self-start !min-w-0"
            onClick={onToggleBlocked}
            disabled={isBlocking}
          >
            <Ban className="size-4" />
            {patient.blocked ? t('unblockPatient') : t('blockPatient')}
          </Button>
        </div>
      )}
    </aside>
  )
}



export function DeletePatientDialog({
  patient,
  isOpen,
  onCancel,
  onConfirm,
}: {
  patient: PracticePatient | undefined,
  isOpen: boolean,
  onCancel: () => void,
  onConfirm: () => void,
}) {
  const t = useAdministrationTranslation()
  if (!patient) {
    return null
  }

  return (
    <ConfirmDialog
      isOpen={isOpen}
      titleElement={t('deletePatientTitle')}
      description={t('deletePatientDescription', {
        name: patientProfileFullName(patient),
      })}
      confirmType="negative"
      onCancel={onCancel}
      onConfirm={onConfirm}
    />
  )
}
