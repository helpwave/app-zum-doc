import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import type {
  AppLocale,
  CompletePracticeOnboardingInput,
  DoctorsOffice,
  PracticeMyData,
  PracticeOnboardingStatus
} from '@app-zum-doc/core/api'
import { portalBaseUrl } from '@/lib/portal'
import * as portal from '@app-zum-doc/portal-api'
import { type MutationHookOptions, type QueryHookOptions } from './queryHook'
import { doctorsOfficeKeys, onboardingKeys, practiceKeys } from './queryKeys'

export function usePracticeOnboardingStatus(
  options: QueryHookOptions<undefined, PracticeOnboardingStatus> = {}
) {
  return useQuery({
    ...options,
    queryKey: onboardingKeys.status,
    queryFn: () => portal.fetchPracticeOnboardingStatus(portalBaseUrl()),
  })
}

export function usePracticeMyData(
  options: QueryHookOptions<undefined, PracticeMyData> = {}
) {
  return useQuery({
    ...options,
    queryKey: onboardingKeys.myData,
    queryFn: () => portal.fetchPracticeMyData(portalBaseUrl()),
  })
}

type CompletePracticeOnboardingVariables = {
  locale: AppLocale,
  input: CompletePracticeOnboardingInput,
}

export function useCompletePracticeOnboarding(
  options: MutationHookOptions<DoctorsOffice, CompletePracticeOnboardingVariables> = {}
) {
  const queryClient = useQueryClient()
  const { onSuccess, ...rest } = options

  return useMutation({
    ...rest,
    mutationFn: (input: CompletePracticeOnboardingVariables) =>
      portal.completePracticeOnboarding(portalBaseUrl(), input),
    onSuccess: async (...args) => {
      const [office, { locale }] = args
      queryClient.setQueryData(
        doctorsOfficeKeys.detail({ id: office.id, locale }),
        office
      )
      queryClient.setQueryData(onboardingKeys.status, {
        hasDoctorsOffice: true,
      })
      await queryClient.invalidateQueries({ queryKey: practiceKeys.all })
      await queryClient.invalidateQueries({ queryKey: onboardingKeys.all })
      await onSuccess?.(...args)
    },
  })
}
