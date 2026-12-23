import { useState, type ReactNode } from 'react'
import { useRouter } from 'next/router'
import { usePracticeOnboardingStatus } from '@/hooks'
import { OnboardingLoadingScreen } from '@/components/onboarding/onboarding-loading-screen'
import { OnboardingStepper } from '@/components/onboarding/onboarding-stepper'
import { QueryState } from '@/components/layout/Page'
import { useAdministrationTranslation } from '@/i18n/useAdministrationTranslation'

export function OnboardingGate({
  children,
}: {
  children: ReactNode,
}) {
  const t = useAdministrationTranslation()
  const router = useRouter()
  const statusQuery = usePracticeOnboardingStatus()
  const [isComplete, setIsComplete] = useState(false)

  const onCompleted = () => {
    setIsComplete(true)
    void statusQuery.refetch()
    void router.replace('/')
  }

  if (statusQuery.isSuccess && (statusQuery.data.hasDoctorsOffice || isComplete)) {
    return <>{children}</>
  }

  if (!statusQuery.isSuccess) {
    if (statusQuery.isError) {
      return (
        <div className="flex items-center justify-center w-full h-dvh p-6">
          <QueryState
            isPending={false}
            isError
            error={statusQuery.error}
            onRetry={() => {
              void statusQuery.refetch()
            }}
            loadingLabel={t('onboardingLoading')}
          >
            <span />
          </QueryState>
        </div>
      )
    }
    return <OnboardingLoadingScreen />
  }

  return <OnboardingStepper onCompleted={onCompleted} />
}
