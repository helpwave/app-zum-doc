import {
  toAppLocale,
  type PracticeRequest
} from '@app-zum-doc/core/api'
import { RequestStatusChip } from '@/components/request-chips'
import { ActionCard } from '@helpwave/hightide'
import { useAdministrationTranslation, useLocale } from '@/i18n/useAdministrationTranslation'
import { practicePatientLabel } from '@/lib/patient-label'
import { practiceRequestTitle } from '@/lib/request-title'

export function RequestListRow({
  request,
  onSelect,
}: {
  request: PracticeRequest,
  onSelect: (requestId: string) => void,
}) {
  const t = useAdministrationTranslation()
  const { locale: localizationLocale } = useLocale()
  const locale = toAppLocale(localizationLocale)
  const patient = practicePatientLabel(request.patient, t)

  return (
    <ActionCard
      title={practiceRequestTitle(request, t, locale)}
      description={patient}
      onClick={() => onSelect(request.id)}
      trailing={<RequestStatusChip status={request.status} />}
    />
  )
}
