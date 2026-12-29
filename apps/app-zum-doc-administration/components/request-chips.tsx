import { Chip } from '@helpwave/hightide'
import type { PatientRequestStatus, PatientRequestType } from '@app-zum-doc/core/api'
import { useAdministrationTranslation } from '@/i18n/useAdministrationTranslation'
import { requestStatusLabel, requestTypeLabel } from '@/lib/labels'

type ChipColor = 'primary' | 'secondary' | 'positive' | 'warning' | 'negative' | 'neutral'

export function statusChipColor(status: PatientRequestStatus): ChipColor {
  if (status === 'cancelled' || status === 'declined' || status === 'no_show' || status === 'expired') {
    return 'negative'
  }
  if (status === 'requested' || status === 'inProgress' || status === 'offered' || status === 'reschedule_requested') {
    return 'warning'
  }
  if (status === 'elapsed' || status === 'closed') {
    return 'neutral'
  }
  return 'positive'
}

export function typeChipColor(kind: PatientRequestType): ChipColor {
  if (kind === 'appointment') {
    return 'secondary'
  }
  if (kind === 'prescription') {
    return 'primary'
  }
  if (kind === 'chat') {
    return 'secondary'
  }
  return 'neutral'
}

export function RequestStatusChip({ status }: { status: PatientRequestStatus }) {
  const t = useAdministrationTranslation()
  return (
    <Chip color={statusChipColor(status)} coloringStyle="tonal" size="sm">
      {requestStatusLabel(status, t)}
    </Chip>
  )
}

export function RequestTypeChip({ kind }: { kind: PatientRequestType }) {
  const t = useAdministrationTranslation()
  return (
    <Chip color={typeChipColor(kind)} coloringStyle="tonal" size="sm">
      {requestTypeLabel(kind, t)}
    </Chip>
  )
}
