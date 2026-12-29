import { useMemo, useState } from 'react'
import { Button, Select } from '@helpwave/hightide'
import {
  appointmentSlotDurationMs,
  type AppointmentCommand,
  type Appointment,
  type PatientProfileSummary,
  type PracticePatient
} from '@app-zum-doc/core/api'
import { useApplyAppointmentCommand, usePracticeConversations } from '@/hooks'
import { useAdministrationTranslation } from '@/i18n/useAdministrationTranslation'

export function AppointmentWorkflowActions({
  request,
}: {
  request: Appointment & { patient: PatientProfileSummary },
}) {
  const t = useAdministrationTranslation()
  const apply = useApplyAppointmentCommand()
  const conversations = usePracticeConversations()
  const [slotStart, setSlotStart] = useState('')
  const groupId = request.groupId
    ?? conversations.data?.find((conversation) => conversation.user.id === request.patient.id)?.id
    ?? ''

  const send = (command: AppointmentCommand) => {
    apply.mutate({
      id: request.id,
      groupId,
      requestSequenceNumber: request.requestSequenceNumber,
      command,
    })
  }

  const offerSlot = () => {
    if (slotStart.trim().length === 0) {
      return
    }
    const start = new Date(slotStart)
    const end = new Date(start.getTime() + appointmentSlotDurationMs)
    send({
      t: 'appt.offer',
      slots: [{
        id: `offer-${start.getTime()}`,
        from: start.toISOString(),
        to: end.toISOString(),
      }],
    })
  }

  const confirmSlot = () => {
    if (slotStart.trim().length === 0) {
      return
    }
    const start = new Date(slotStart)
    const end = new Date(start.getTime() + appointmentSlotDurationMs)
    send({
      t: 'appt.confirm',
      slot: {
        id: `confirm-${start.getTime()}`,
        from: start.toISOString(),
        to: end.toISOString(),
      },
    })
  }

  return (
    <div className="flex-col-4">
      {(request.status === 'requested' || request.status === 'offered' || request.status === 'reschedule_requested' || request.status === 'confirmed') && (
        <label className="flex-col-2">
          <span className="text-description">{t('offerSlot')}</span>
          <input
            className="rounded-md border px-3 py-2"
            type="datetime-local"
            value={slotStart}
            onChange={(event) => setSlotStart(event.target.value)}
          />
        </label>
      )}
      <div className="flex flex-wrap gap-2 justify-end">
        {(request.status === 'requested' || request.status === 'reschedule_requested' || request.status === 'offered' || request.status === 'confirmed') && (
          <>
            <Button color="primary" isProcessing={apply.isPending} onClick={offerSlot}>
              {t('actionOffer')}
            </Button>
            <Button color="primary" isProcessing={apply.isPending} onClick={confirmSlot}>
              {t('actionConfirm')}
            </Button>
          </>
        )}
        {request.status === 'requested' && (
          <Button
            color="negative"
            isProcessing={apply.isPending}
            onClick={() => send({ t: 'appt.decline', code: 'unavailable', text: t('declineRequest') })}
          >
            {t('declineRequest')}
          </Button>
        )}
        {request.status === 'reschedule_requested' && (
          <Button
            color="negative"
            isProcessing={apply.isPending}
            onClick={() => send({ t: 'appt.decline', code: 'keep', text: t('actionKeepAppointment') })}
          >
            {t('actionKeepAppointment')}
          </Button>
        )}
        {request.status === 'confirmed' && (
          <Button color="primary" isProcessing={apply.isPending} onClick={() => send({ t: 'appt.remind' })}>
            {t('actionRemind')}
          </Button>
        )}
        {(request.status === 'confirmed' || request.status === 'elapsed') && (
          <>
            <Button color="primary" isProcessing={apply.isPending} onClick={() => send({ t: 'appt.complete' })}>
              {t('actionComplete')}
            </Button>
            <Button color="negative" isProcessing={apply.isPending} onClick={() => send({ t: 'appt.no_show' })}>
              {t('actionNoShow')}
            </Button>
          </>
        )}
        {(request.status === 'requested' || request.status === 'offered' || request.status === 'confirmed' || request.status === 'reschedule_requested') && (
          <Button color="negative" isProcessing={apply.isPending} onClick={() => send({ t: 'appt.cancel' })}>
            {t('actionCancel')}
          </Button>
        )}
      </div>
    </div>
  )
}

export function StartAppointmentForm({
  patients,
}: {
  patients: PracticePatient[],
}) {
  const t = useAdministrationTranslation()
  const apply = useApplyAppointmentCommand()
  const conversations = usePracticeConversations()
  const [patientId, setPatientId] = useState<string | null>(null)
  const [slotStart, setSlotStart] = useState('')
  const options = useMemo(() => {
    const conversationPatients = new Set((conversations.data ?? []).map((conversation) => conversation.user.id))
    return patients
      .filter((patient) => conversationPatients.has(patient.id))
      .map((patient) => ({
        id: patient.id,
        label: `${patient.firstName} ${patient.lastName}`.trim(),
      }))
  }, [conversations.data, patients])

  const start = (kind: 'offer' | 'confirm') => {
    const conversation = conversations.data?.find((item) => item.user.id === patientId)
    if (conversation == null || slotStart.trim().length === 0) {
      return
    }
    const startAt = new Date(slotStart)
    const end = new Date(startAt.getTime() + appointmentSlotDurationMs)
    const slot = {
      id: `${kind}-${startAt.getTime()}`,
      from: startAt.toISOString(),
      to: end.toISOString(),
    }
    apply.mutate({
      groupId: conversation.id,
      requestSequenceNumber: 0,
      command: kind === 'offer'
        ? { t: 'appt.offer', slots: [slot] }
        : { t: 'appt.confirm', slot },
    })
  }

  return (
    <div className="flex-col-4 rounded-lg border p-4">
      <h2 className="typography-title-sm">{t('startAppointment')}</h2>
      <Select
        value={patientId}
        onValueChange={setPatientId}
        placeholder={t('patient')}
      >
        {options.map((option) => (
          <Select.Option key={option.id} value={option.id} label={option.label} />
        ))}
      </Select>
      <input
        className="rounded-md border px-3 py-2"
        type="datetime-local"
        value={slotStart}
        onChange={(event) => setSlotStart(event.target.value)}
      />
      <div className="flex flex-wrap gap-2 justify-end">
        <Button color="primary" isProcessing={apply.isPending} onClick={() => start('offer')}>
          {t('actionOffer')}
        </Button>
        <Button color="primary" isProcessing={apply.isPending} onClick={() => start('confirm')}>
          {t('actionConfirm')}
        </Button>
      </div>
    </div>
  )
}
