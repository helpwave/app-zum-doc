import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { portalBaseUrl } from '@/lib/portal'
import * as portal from '@app-zum-doc/portal-api'
import type {
  ConversationPreview,
  DoctorsOffice,
  Message,
  PatientRequestStatus,
  PatientRequestType,
  PracticeOverview,
  PracticePatient,
  PracticeRequest,
  CreatePracticePatientInput,
  IdentificationCodeDuration,
  PatientIdentificationCode,
  UpdateDoctorsOfficeInput
} from '@app-zum-doc/core/api'
import {
  assertNotUndefined,
  type MutationHookOptions,
  type QueryHookOptions,
  withEnabled
} from './queryHook'
import {
  appointmentKeys,
  doctorsOfficeKeys,
  homeKeys,
  practiceConversationKeys,
  practiceKeys,
  prescriptionKeys,
  referralKeys
} from './queryKeys'

type UsePracticeOverviewParameters = {
  officeId: string,
}
type UsePracticeOverviewProps = QueryHookOptions<
  UsePracticeOverviewParameters,
  PracticeOverview
>

export function usePracticeOverview({
  parameters,
  ...options
}: UsePracticeOverviewProps) {
  return useQuery({
    ...options,
    queryKey: practiceKeys.overview(parameters),
    queryFn: () => portal.fetchPracticeOverview(portalBaseUrl(), assertNotUndefined(parameters)),
    enabled: withEnabled(
      parameters !== undefined,
      options.enabled
    ),
  })
}

export function usePracticePatients(
  options: QueryHookOptions<undefined, PracticePatient[]> = {}
) {
  return useQuery({
    ...options,
    queryKey: practiceKeys.patients,
    queryFn: () => portal.fetchPracticePatients(portalBaseUrl()),
  })
}

export function useCreatePracticePatient(
  options: MutationHookOptions<PracticePatient, CreatePracticePatientInput> = {}
) {
  const queryClient = useQueryClient()
  const { onSuccess, ...rest } = options

  return useMutation({
    ...rest,
    mutationFn: (input) => portal.createPracticePatient(portalBaseUrl(), input),
    onSuccess: async (...args) => {
      await queryClient.invalidateQueries({ queryKey: practiceKeys.all })
      await onSuccess?.(...args)
    },
  })
}

type CreatePatientIdentificationCodeVariables = {
  profileId: string,
  duration: IdentificationCodeDuration,
}

export function useCreatePatientIdentificationCode(
  options: MutationHookOptions<
    PatientIdentificationCode,
    CreatePatientIdentificationCodeVariables
  > = {}
) {
  const { onSuccess, ...rest } = options

  return useMutation({
    ...rest,
    mutationFn: (input) => portal.createPatientIdentificationCode(portalBaseUrl(), input),
    onSuccess: async (...args) => {
      await onSuccess?.(...args)
    },
  })
}

export function useDeletePracticePatient(
  options: MutationHookOptions<void, string> = {}
) {
  const queryClient = useQueryClient()
  const { onSuccess, ...rest } = options

  return useMutation({
    ...rest,
    mutationFn: (profileId) => portal.deletePracticePatient(portalBaseUrl(), profileId),
    onSuccess: async (...args) => {
      await queryClient.invalidateQueries({ queryKey: practiceKeys.all })
      await onSuccess?.(...args)
    },
  })
}

type SetPracticePatientBlockedVariables = {
  profileId: string,
  blocked: boolean,
}

export function useSetPracticePatientBlocked(
  options: MutationHookOptions<
    PracticePatient,
    SetPracticePatientBlockedVariables
  > = {}
) {
  const queryClient = useQueryClient()
  const { onSuccess, ...rest } = options

  return useMutation({
    ...rest,
    mutationFn: (input) => portal.setPracticePatientBlocked(portalBaseUrl(), input),
    onSuccess: async (...args) => {
      await queryClient.invalidateQueries({ queryKey: practiceKeys.all })
      await onSuccess?.(...args)
    },
  })
}

type UsePracticeRequestsParameters = {
  officeId: string,
  kind?: PatientRequestType,
  status?: PatientRequestStatus,
}
type UsePracticeRequestsProps = QueryHookOptions<
  UsePracticeRequestsParameters,
  PracticeRequest[]
>

export function usePracticeRequests({
  parameters,
  ...options
}: UsePracticeRequestsProps) {
  return useQuery({
    ...options,
    queryKey: practiceKeys.requests(parameters),
    queryFn: () => portal.fetchPracticeRequests(portalBaseUrl(), assertNotUndefined(parameters)),
    enabled: withEnabled(
      parameters !== undefined,
      options.enabled
    ),
  })
}

type UsePracticeRequestParameters = {
  id: string,
}
type UsePracticeRequestProps = QueryHookOptions<
  UsePracticeRequestParameters,
  PracticeRequest
>

export function usePracticeRequest({
  parameters,
  enabled,
  ...options
}: UsePracticeRequestProps) {
  return useQuery({
    ...options,
    queryKey: practiceKeys.request(parameters),
    queryFn: () => portal.fetchPracticeRequest(portalBaseUrl(), assertNotUndefined(parameters)),
    enabled: withEnabled(
      parameters !== undefined,
      enabled
    ),
  })
}

type UpdatePatientRequestStatusVariables = {
  id: string,
  kind: PatientRequestType,
  status: PatientRequestStatus,
  profileId?: string,
}

export function useUpdatePatientRequestStatus(
  options: MutationHookOptions<
    PracticeRequest,
    UpdatePatientRequestStatusVariables
  > = {}
) {
  const queryClient = useQueryClient()
  const { onSuccess, ...rest } = options

  return useMutation({
    ...rest,
    mutationFn: (variables: UpdatePatientRequestStatusVariables) =>
      portal.updatePatientRequestStatus(portalBaseUrl(), variables),
    onSuccess: async (...args) => {
      const [request] = args
      queryClient.setQueryData(
        practiceKeys.request({ id: request.id }),
        request
      )
      if (request.kind === 'appointment') {
        queryClient.setQueryData(
          appointmentKeys.detail({ id: request.id }),
          request
        )
      }
      if (request.kind === 'prescription') {
        queryClient.setQueryData(
          prescriptionKeys.detail({ id: request.id }),
          request
        )
      }
      if (request.kind === 'referral') {
        queryClient.setQueryData(
          referralKeys.detail({ id: request.id }),
          request
        )
      }
      await queryClient.invalidateQueries({ queryKey: practiceKeys.all })
      await queryClient.invalidateQueries({ queryKey: practiceConversationKeys.all })
      await queryClient.invalidateQueries({ queryKey: homeKeys.all })
      await onSuccess?.(...args)
    },
  })
}

type ApplyAppointmentCommandVariables = {
  id?: string,
  groupId?: string,
  requestSequenceNumber?: number,
  command: unknown,
}

export function useApplyAppointmentCommand(
  options: MutationHookOptions<
    PracticeRequest,
    ApplyAppointmentCommandVariables
  > = {}
) {
  const queryClient = useQueryClient()
  const { onSuccess, ...rest } = options

  return useMutation({
    ...rest,
    mutationFn: (variables: ApplyAppointmentCommandVariables) =>
      portal.applyAppointmentCommand(portalBaseUrl(), variables),
    onSuccess: async (...args) => {
      const [request] = args
      queryClient.setQueryData(
        practiceKeys.request({ id: request.id }),
        request
      )
      queryClient.setQueryData(
        appointmentKeys.detail({ id: request.id }),
        request
      )
      await queryClient.invalidateQueries({ queryKey: practiceKeys.all })
      await queryClient.invalidateQueries({ queryKey: homeKeys.all })
      await onSuccess?.(...args)
    },
  })
}

type UpdateDoctorsOfficeVariables = {
  officeId: string,
  input: UpdateDoctorsOfficeInput,
}

export function useUpdateDoctorsOffice(
  options: MutationHookOptions<DoctorsOffice, UpdateDoctorsOfficeVariables> = {}
) {
  const queryClient = useQueryClient()
  const { onSuccess, ...rest } = options

  return useMutation({
    ...rest,
    mutationFn: (variables: UpdateDoctorsOfficeVariables) =>
      portal.updateDoctorsOffice(portalBaseUrl(), variables),
    onSuccess: async (...args) => {
      const [office, { officeId }] = args
      queryClient.setQueryData(
        doctorsOfficeKeys.detail({ id: officeId }),
        office
      )
      await queryClient.invalidateQueries({ queryKey: practiceKeys.all })
      await onSuccess?.(...args)
    },
  })
}

export function usePracticeConversations(
  options: QueryHookOptions<undefined, ConversationPreview[]> = {}
) {
  return useQuery({
    ...options,
    queryKey: practiceConversationKeys.list,
    queryFn: () => portal.fetchPracticeConversations(portalBaseUrl()),
  })
}

type UsePracticeConversationParameters = {
  conversationId: string,
}
type UsePracticeConversationProps = QueryHookOptions<
  UsePracticeConversationParameters,
  ConversationPreview
>

export function usePracticeConversation({
  parameters,
  enabled,
  ...options
}: UsePracticeConversationProps) {
  return useQuery({
    ...options,
    queryKey: practiceConversationKeys.detail(parameters),
    queryFn: () => portal.fetchPracticeConversation(portalBaseUrl(), assertNotUndefined(parameters)),
    enabled: withEnabled(
      parameters !== undefined,
      enabled
    ),
  })
}

type UsePracticeMessagesParameters = {
  conversationId: string,
}
type UsePracticeMessagesProps = QueryHookOptions<
  UsePracticeMessagesParameters,
  Message[]
>

export function usePracticeMessages({
  parameters,
  enabled,
  ...options
}: UsePracticeMessagesProps) {
  return useQuery({
    ...options,
    queryKey: practiceConversationKeys.messages(parameters),
    queryFn: () => portal.fetchPracticeMessages(portalBaseUrl(), assertNotUndefined(parameters)),
    enabled: withEnabled(
      parameters !== undefined,
      enabled
    ),
  })
}

export function useMarkPracticeConversationRead(
  options: MutationHookOptions<ConversationPreview[], string> = {}
) {
  const queryClient = useQueryClient()
  const { onSuccess, ...rest } = options

  return useMutation({
    ...rest,
    mutationFn: (conversationId: string) =>
      portal.markPracticeConversationRead(portalBaseUrl(), conversationId),
    onSuccess: async (...args) => {
      await queryClient.invalidateQueries({
        queryKey: practiceConversationKeys.all,
      })
      await onSuccess?.(...args)
    },
  })
}

type UseSendPracticeMessageProps = {
  conversationId: string,
} & MutationHookOptions<Message[], string>

export function useSendPracticeMessage({
  conversationId,
  ...options
}: UseSendPracticeMessageProps) {
  const queryClient = useQueryClient()
  const { onSuccess, ...rest } = options

  return useMutation({
    ...rest,
    mutationFn: (body: string) => portal.sendPracticeMessage(portalBaseUrl(), conversationId, body),
    onSuccess: async (...args) => {
      const [messages] = args
      queryClient.setQueryData(
        practiceConversationKeys.messages({ conversationId }),
        messages
      )
      await queryClient.invalidateQueries({
        queryKey: practiceConversationKeys.all,
      })
      await onSuccess?.(...args)
    },
  })
}
