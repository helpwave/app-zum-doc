import type { ReactNode } from 'react'
import { useMemo, useState } from 'react'
import { Button, Dialog, Select } from '@helpwave/hightide'
import { MessageSquare } from 'lucide-react'
import {
  formatPatientDateOfBirth,
  isPracticeAppointment,
  isPracticeChat,
  isPracticePrescription,
  isPracticeReferral,
  nextPatientRequestStatuses,
  patientProfileFullName,
  toAppLocale,
  type ChatCommunication,
  type PatientRequestStatus,
  type PracticePatient
} from '@app-zum-doc/core/api'
import {
  usePracticePatients,
  usePracticeRequest,
  useUpdatePatientRequestStatus
} from '@/hooks'
import { QueryState } from '@/components/layout/Page'
import { NavigationListTile } from '@/components/layout/navigation-list-tile'
import { PatientDetailPanel } from '@/components/patients/patient-detail-panel'
import { RequestStatusChip, RequestTypeChip } from '@/components/request-chips'
import { AppointmentWorkflowActions } from '@/components/requests/appointment-workflow-actions'
import { useAdministrationTranslation, useLocale } from '@/i18n/useAdministrationTranslation'
import { statusActionLabel } from '@/lib/labels'
import { practiceRequestTitle } from '@/lib/request-title'
import { specializationLabel } from '@/lib/specializations'

const newPatientValue = 'new'
const noPatients: PracticePatient[] = []

function calendarKey(date: Date): string {
  const month = `${date.getMonth() + 1}`.padStart(2, '0')
  const day = `${date.getDate()}`.padStart(2, '0')
  return `${date.getFullYear()}-${month}-${day}`
}

function samePatient(patient: PracticePatient, request: ChatCommunication): boolean {
  return patient.firstName.trim().toLocaleLowerCase() === request.firstName.trim().toLocaleLowerCase()
    && patient.lastName.trim().toLocaleLowerCase() === request.lastName.trim().toLocaleLowerCase()
    && calendarKey(patient.dateOfBirth) === calendarKey(request.dateOfBirth)
}

function RequestAttribute({
  label,
  children,
}: {
  label: string,
  children: ReactNode,
}) {
  return (
    <>
      <dt className="text-description whitespace-nowrap">{label}</dt>
      <dd className="min-w-0 text-left">{children}</dd>
    </>
  )
}

export function RequestDetailDialog({
  isOpen,
  requestId,
  onClose,
}: {
  isOpen: boolean,
  requestId: string | null,
  onClose: () => void,
}) {
  const t = useAdministrationTranslation()
  const { locale: localizationLocale } = useLocale()
  const locale = toAppLocale(localizationLocale)
  const requestQuery = usePracticeRequest({
    parameters: requestId ? { id: requestId } : undefined,
    enabled: requestId != null,
  })
  const patientsQuery = usePracticePatients({ enabled: requestId != null })
  const updateStatus = useUpdatePatientRequestStatus()
  const request = requestQuery.data
  const patients = patientsQuery.data ?? noPatients
  const chatRequest = request && isPracticeChat(request) ? request : undefined
  const matchedPatient = useMemo(
    () => chatRequest ? patients.find((item) => samePatient(item, chatRequest)) : undefined,
    [chatRequest, patients]
  )
  const preferredPatientId = matchedPatient?.id ?? newPatientValue
  const requestKey = chatRequest?.id ?? ''
  const [selection, setSelection] = useState({
    requestKey,
    preferredPatientId,
    value: preferredPatientId,
  })
  if (
    selection.requestKey !== requestKey
    || (selection.preferredPatientId !== preferredPatientId && selection.value === selection.preferredPatientId)
  ) {
    setSelection({
      requestKey,
      preferredPatientId,
      value: preferredPatientId,
    })
  }
  const selectedPatientId = selection.value
  const setSelectedPatientId = (value: string) => {
    setSelection({
      requestKey,
      preferredPatientId,
      value,
    })
  }
  const patientOptions = useMemo(() => {
    if (!chatRequest) {
      return []
    }
    const existing = patients.map((item) => ({
      id: item.id,
      label: `${patientProfileFullName(item)} · ${formatPatientDateOfBirth(item.dateOfBirth, locale)}`,
    }))
    if (matchedPatient) {
      return existing
    }
    const writtenName = `${chatRequest.firstName} ${chatRequest.lastName}`.trim()
    return [
      {
        id: newPatientValue,
        label: `${t('newPatientEntry')}: ${writtenName}`,
      },
      ...existing,
    ]
  }, [chatRequest, locale, matchedPatient, patients, t])
  const pendingChat = chatRequest?.status === 'requested'
  const patient = pendingChat
    ? patients.find((item) => item.id === selectedPatientId)
    : patients.find((item) => item.id === request?.patient.id)
  const nextStatuses = request && !pendingChat && request.kind !== 'appointment'
    ? nextPatientRequestStatuses(request.kind, request.status)
    : []

  const onStatus = (status: PatientRequestStatus, profileId?: string) => {
    if (!request) {
      return
    }
    updateStatus.mutate({
      id: request.id,
      kind: request.kind,
      status,
      profileId,
    })
  }

  return (
    <Dialog
      isOpen={isOpen}
      isModal
      className="w-full max-w-5xl"
      titleElement={request ? practiceRequestTitle(request, t, locale) : t('requestDetail')}
      description=""
      onClose={onClose}
    >
      <QueryState
        isPending={requestQuery.isPending || patientsQuery.isPending}
        isError={requestQuery.isError}
        error={requestQuery.error}
        onRetry={() => void requestQuery.refetch()}
        loadingLabel={t('loadingRequest')}
      >
        {request && (
          <div className="flex-col-6">
            <div className="flex flex-col gap-6 items-start tablet:flex-row">
              <div className="flex-col-6 min-w-0 flex-1 w-full justify-between self-stretch">
                <div className="flex-col-4">
                  <div className="flex-row-2 items-center">
                    <RequestTypeChip kind={request.kind} />
                    <RequestStatusChip status={request.status} />
                  </div>

                  <dl className="grid grid-cols-[auto_minmax(0,1fr)] gap-x-8 gap-y-3 items-start">
                    {isPracticeAppointment(request) && (
                      <>
                        <RequestAttribute label={t('date')}>{request.date}</RequestAttribute>
                        <RequestAttribute label={t('time')}>{request.time}</RequestAttribute>
                        <RequestAttribute label={t('emergency')}>
                          {request.isEmergency ? t('yes') : t('no')}
                        </RequestAttribute>
                        {request.sickNote && (
                          <RequestAttribute label={t('sickNote')}>
                            {request.sickNote}
                          </RequestAttribute>
                        )}
                        {request.note && (
                          <RequestAttribute label={t('note')}>{request.note}</RequestAttribute>
                        )}
                      </>
                    )}
                    {isPracticePrescription(request) && (
                      <>
                        <RequestAttribute label={t('shipByMail')}>
                          {request.shipByMail ? t('yes') : t('no')}
                        </RequestAttribute>
                        <RequestAttribute label={t('medications')}>
                          {request.medications.map((medication) => (
                            <div key={medication.id}>
                              {medication.name} ({medication.size})
                            </div>
                          ))}
                        </RequestAttribute>
                        {request.note && (
                          <RequestAttribute label={t('note')}>{request.note}</RequestAttribute>
                        )}
                      </>
                    )}
                    {isPracticeReferral(request) && (
                      <>
                        <RequestAttribute label={t('specialization')}>
                          {specializationLabel(request.specialization, request.specialization, t)}
                        </RequestAttribute>
                        <RequestAttribute label={t('reason')}>{request.reason}</RequestAttribute>
                      </>
                    )}
                    {isPracticeChat(request) && (
                      <>
                        <RequestAttribute label={t('dateOfBirth')}>
                          {formatPatientDateOfBirth(request.dateOfBirth, locale)}
                        </RequestAttribute>
                        <RequestAttribute label={t('requestMessage')}>
                          {request.message}
                        </RequestAttribute>
                        {request.status === 'requested' && (
                          <RequestAttribute label={t('patient')}>
                            <Select
                              value={selectedPatientId}
                              onValueChange={(next) => {
                                if (next) {
                                  setSelectedPatientId(next)
                                }
                              }}
                            >
                              {patientOptions.map((option) => (
                                <Select.Option
                                  key={option.id}
                                  value={option.id}
                                  label={option.label}
                                />
                              ))}
                            </Select>
                          </RequestAttribute>
                        )}
                      </>
                    )}
                  </dl>
                </div>

                <div className="flex-col-4">
                  {(request.kind !== 'chat' || request.status === 'confirmed') && (
                    <NavigationListTile
                      href={`/chat/${request.patient.id}?requestId=${request.id}`}
                      title={t('openChat')}
                      description={patientProfileFullName(request.patient)}
                      leading={<MessageSquare className="size-5 shrink-0" />}
                      onClick={onClose}
                    />
                  )}

                  {pendingChat && (
                    <div className="flex flex-wrap gap-2 justify-end">
                      <Button
                        color="negative"
                        isProcessing={updateStatus.isPending}
                        onClick={() => onStatus('cancelled')}
                      >
                        {t('declineRequest')}
                      </Button>
                      <Button
                        color="primary"
                        disabled={selectedPatientId.length === 0}
                        isProcessing={updateStatus.isPending}
                        onClick={() => onStatus('confirmed', selectedPatientId)}
                      >
                        {t('acceptRequest')}
                      </Button>
                    </div>
                  )}

                  {request.kind === 'appointment' && isPracticeAppointment(request) && (
                    <AppointmentWorkflowActions request={request} />
                  )}

                  {nextStatuses.length > 0 && (
                    <div className="flex flex-wrap gap-2 justify-end">
                      {nextStatuses.map((status) => (
                        <Button
                          key={status}
                          color={status === 'cancelled' ? 'negative' : 'primary'}
                          isProcessing={updateStatus.isPending}
                          onClick={() => onStatus(status)}
                        >
                          {statusActionLabel(status, t)}
                        </Button>
                      ))}
                    </div>
                  )}
                </div>
              </div>

              {patient && (
                <PatientDetailPanel
                  patient={patient}
                  locale={locale}
                />
              )}
            </div>
          </div>
        )}
      </QueryState>
    </Dialog>
  )
}
