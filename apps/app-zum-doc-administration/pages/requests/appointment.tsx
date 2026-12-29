import type { NextPage } from 'next'
import { RequestListView } from '@/components/requests/request-list-view'
import { StartAppointmentForm } from '@/components/requests/appointment-workflow-actions'
import { usePracticePatients } from '@/hooks'
import { useAdministrationTranslation } from '@/i18n/useAdministrationTranslation'
import { requestStatusFiltersForKind } from '@/lib/navigation'

const AppointmentRequestsPage: NextPage = () => {
  const t = useAdministrationTranslation()
  const patientsQuery = usePracticePatients()

  return (
    <RequestListView
      kind="appointment"
      title={t('navAppointments')}
      description={t('appointmentsDescription')}
      includedStatuses={requestStatusFiltersForKind('appointment')}
      header={<StartAppointmentForm patients={patientsQuery.data ?? []} />}
    />
  )
}

export default AppointmentRequestsPage
