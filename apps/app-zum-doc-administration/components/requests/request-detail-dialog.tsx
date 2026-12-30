import type { ReactNode } from 'react'
import { useMemo, useState } from 'react'
import { Button, Dialog } from '@helpwave/hightide'
import { MessageSquare } from 'lucide-react'
import {
  formatPatientDateOfBirth,
  hasPersonalInformation,
  isPracticeAppointment,
  isPracticeChat,
  isPracticePrescription,
  isPracticeReferral,
  nextPatientRequestStatuses,
  patientProfileFullName,
  suggestedPatientsForIdentification,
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
import { practicePatientLabel } from '@/lib/patient-label'
import { practiceRequestTitle } from '@/lib/request-title'
import { specializationLabel } from '@/lib/specializations'

const noPatients: PracticePatient[] = []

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

function chatPersonalInformation(request: ChatCommunication) {
  return request.identification?.personalInformation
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
  const suggestions = useMemo(
    () => chatRequest
      ? suggestedPatientsForIdentification(patients, chatPersonalInformation(chatRequest))
      : [],
    [chatRequest, patients]
  )
  const requestKey = chatRequest?.id ?? ''
  const [selection, setSelection] = useState({
    requestKey,
    value: '',
  })
  if (selection.requestKey !== requestKey) {
    setSelection({
      requestKey,
      value: '',
    })
  }
  const selectedPatientId = selection.value
  const pendingChat = chatRequest?.status === 'requested'
  const linkedPatient = patients.find((item) => item.id === request?.patient.id)
  const selectedPatient = patients.find((item) => item.id === selectedPatientId)
  const patient = pendingChat ? selectedPatient : linkedPatient
  const nextStatuses = request && !pendingChat && request.kind !== 'appointment'
    ? nextPatientRequestStatuses(request.kind, request.status)
    : []
  const canAddPatient = chatRequest != null && hasPersonalInformation(chatPersonalInformation(chatRequest))
  const chatHref = chatRequest?.conversationId
    ?? (request?.patient.id ? `/chat/${request.patient.id}` : '')
  const openChatHref = chatRequest?.conversationId
    ? `/chat/${chatRequest.conversationId}?requestId=${chatRequest.id}`
    : chatHref.length > 0
      ? `${chatHref}?requestId=${request?.id ?? ''}`
      : ''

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
                        <RequestAttribute label={t('patient')}>
                          {practicePatientLabel(request.patient, t)}
                        </RequestAttribute>
                        {hasPersonalInformation(chatPersonalInformation(request)) && (
                          <RequestAttribute label={t('dateOfBirth')}>
                            {formatPatientDateOfBirth(request.dateOfBirth, locale)}
                          </RequestAttribute>
                        )}
                        {request.identification?.patientCode && (
                          <RequestAttribute label={t('identificationCode')}>
                            {request.identification.patientCode}
                          </RequestAttribute>
                        )}
                        <RequestAttribute label={t('requestMessage')}>
                          {request.message}
                        </RequestAttribute>
                        {request.status === 'requested' && (
                          <RequestAttribute label={t('suggestedPatients')}>
                            <div className="flex-col-2">
                              {suggestions.length === 0 ? (
                                <span className="text-description">{t('noSuggestedPatients')}</span>
                              ) : suggestions.map((item) => (
                                <Button
                                  key={item.id}
                                  color={selectedPatientId === item.id ? 'primary' : 'neutral'}
                                  coloringStyle={selectedPatientId === item.id ? 'tonal' : 'text'}
                                  className="!min-w-0 justify-start"
                                  onClick={() => {
                                    setSelection({
                                      requestKey,
                                      value: item.id,
                                    })
                                  }}
                                >
                                  {`${patientProfileFullName(item)} · ${formatPatientDateOfBirth(item.dateOfBirth, locale)}`}
                                </Button>
                              ))}
                              {canAddPatient && (
                                <Button
                                  color="primary"
                                  coloringStyle="text"
                                  className="!min-w-0 self-start"
                                  isProcessing={updateStatus.isPending}
                                  onClick={() => onStatus('confirmed', 'new')}
                                >
                                  {t('addPatientFromRequest')}
                                </Button>
                              )}
                            </div>
                          </RequestAttribute>
                        )}
                      </>
                    )}
                  </dl>
                </div>

                <div className="flex-col-4">
                  {(request.kind !== 'chat' || request.status === 'confirmed') && openChatHref.length > 0 && (
                    <NavigationListTile
                      href={openChatHref}
                      title={t('openChat')}
                      description={practicePatientLabel(request.patient, t)}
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
                        isProcessing={updateStatus.isPending}
                        onClick={() => onStatus(
                          'confirmed',
                          selectedPatientId.length > 0 ? selectedPatientId : undefined
                        )}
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
