import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { Alert } from "react-native"
import { searchMedicationCatalog } from "@/lib/medication-search"
import {
  specializations,
  type AppLocale,
  type Appointment,
  type CreateAppointmentInput,
  type CreatePrescriptionInput,
  type CreateReferralInput,
  type HomeSummary,
  type Medication,
  type MedicationSearchPage,
  type MedicationSize,
  type PatientProfile,
  type PatientProfileSummary,
  type Prescription,
  type Referral,
  type SearchSpecialization,
  type Substance,
} from "@app-zum-doc/core/api"
import {
  addMedication,
  addSavedDoctor,
  cancelPrescriptionRecord,
  cancelReferralRecord,
  createPrescriptionRecord,
  createReferralRecord,
  readAppointment,
  readHomeSummary,
  readMedications,
  readPatientProfile,
  readPatientProfileById,
  readPatientProfiles,
  readPrescription,
  readReferral,
  readSavedDoctorIds,
  removeMedication,
  removeSavedDoctor,
  savePatientProfile,
} from "@/lib/database/records"
import { sendAppointmentAction, sendAppointmentRequest } from "@/lib/appointments/commands"
import type { AppointmentCommand } from "@app-zum-doc/core/api"

const profileKey = ["local", "profile"] as const
const medicationKey = ["local", "medications"] as const
const doctorKey = ["local", "doctors"] as const
const requestKey = ["local", "requests"] as const

function recordedAlert(locale: AppLocale): void {
  Alert.alert(
    locale === "de-DE" ? "Anfrage gespeichert" : "Request saved",
    locale === "de-DE"
      ? "Die Anfrage wurde auf diesem Gerät gespeichert."
      : "The request was saved on this device.",
  )
}

export function usePatientProfile() {
  return useQuery({
    queryKey: profileKey,
    queryFn: readPatientProfile,
  })
}

export function usePatientProfileById(props: {
  parameters?: { profileId: string },
  enabled?: boolean,
}) {
  return useQuery({
    queryKey: [...profileKey, props.parameters?.profileId ?? ""],
    enabled: props.parameters !== undefined && props.enabled !== false,
    queryFn: () => readPatientProfileById(props.parameters?.profileId ?? ""),
  })
}

export function usePatientProfiles() {
  return useQuery({
    queryKey: [...profileKey, "list"],
    queryFn: readPatientProfiles,
  })
}

export function useSavePatientProfile() {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: (profile: PatientProfile) => savePatientProfile(profile),
    onSuccess: async (profile) => {
      queryClient.setQueryData(profileKey, profile)
      await queryClient.invalidateQueries({ queryKey: profileKey })
    },
  })
}

export function useHomeSummary(props: { parameters?: { locale: AppLocale }, enabled?: boolean }) {
  return useQuery({
    queryKey: [...requestKey, "home", props.parameters?.locale ?? ""],
    enabled: props.parameters !== undefined && props.enabled !== false,
    queryFn: (): Promise<HomeSummary> => readHomeSummary(),
  })
}

export function useMyDoctors() {
  return useQuery({
    queryKey: doctorKey,
    queryFn: async () => ({ doctorIds: await readSavedDoctorIds() }),
  })
}

export function useAddMyDoctor() {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: ({ doctorsOfficeId }: { doctorsOfficeId: string }) => addSavedDoctor(doctorsOfficeId),
    onSuccess: async (myDoctors) => {
      queryClient.setQueryData(doctorKey, myDoctors)
    },
  })
}

export function useRemoveMyDoctor() {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: ({ doctorsOfficeId }: { doctorsOfficeId: string }) => removeSavedDoctor(doctorsOfficeId),
    onSuccess: async (myDoctors) => {
      queryClient.setQueryData(doctorKey, myDoctors)
    },
  })
}

export function usePatientMedications() {
  return useQuery({
    queryKey: medicationKey,
    queryFn: readMedications,
  })
}

export function useMedicationSearch(props: {
  parameters?: { search: string, page: number },
  enabled?: boolean,
  retry?: boolean | number,
}) {
  return useQuery({
    queryKey: [...medicationKey, "search", props.parameters?.search ?? "", props.parameters?.page ?? 1],
    enabled: props.parameters !== undefined && props.enabled !== false,
    retry: props.retry,
    queryFn: () => searchMedicationCatalog({
      search: props.parameters?.search,
      page: props.parameters?.page,
    }) as Promise<MedicationSearchPage>,
  })
}

type AddPatientMedicationInput = {
  catalogId: string,
  name: string,
  size: MedicationSize,
  ingredient: Substance[],
}

export function useAddPatientMedication() {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: (input: AddPatientMedicationInput) => addMedication(input),
    onSuccess: async (medications: Medication[]) => {
      queryClient.setQueryData(medicationKey, medications)
    },
  })
}

export function useRemovePatientMedication() {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: (medicationId: string) => removeMedication(medicationId),
    onSuccess: async (medications: Medication[]) => {
      queryClient.setQueryData(medicationKey, medications)
    },
  })
}

export function useAppointment(props: {
  parameters?: { appointmentId: string, locale: AppLocale },
  enabled?: boolean,
}) {
  return useQuery({
    queryKey: [...requestKey, "appointment", props.parameters?.appointmentId ?? ""],
    enabled: props.parameters !== undefined && props.enabled !== false,
    queryFn: () => readAppointment(props.parameters?.appointmentId ?? ""),
    refetchInterval: 2000,
  })
}

export function useCreateAppointment() {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: async ({ input }: { input: CreateAppointmentInput, locale: AppLocale }) => {
      return sendAppointmentRequest(input)
    },
    onSuccess: async (appointment: Appointment) => {
      queryClient.setQueryData([...requestKey, "appointment", appointment.id], appointment)
      await queryClient.invalidateQueries({ queryKey: requestKey })
    },
  })
}

export function useCancelAppointment() {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: async ({ appointmentId }: { appointmentId: string, locale: AppLocale }) => {
      const appointment = await readAppointment(appointmentId)
      return sendAppointmentAction(appointment, { t: "appt.cancel" })
    },
    onSuccess: async (appointment: Appointment) => {
      queryClient.setQueryData([...requestKey, "appointment", appointment.id], appointment)
      await queryClient.invalidateQueries({ queryKey: requestKey })
    },
  })
}

export function useAppointmentAction() {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: async ({ appointment, command }: { appointment: Appointment, command: AppointmentCommand }) => {
      return sendAppointmentAction(appointment, command)
    },
    onSuccess: async (appointment: Appointment) => {
      queryClient.setQueryData([...requestKey, "appointment", appointment.id], appointment)
      await queryClient.invalidateQueries({ queryKey: requestKey })
    },
  })
}

export function usePrescription(props: {
  parameters?: { id: string, locale: AppLocale },
  enabled?: boolean,
}) {
  return useQuery({
    queryKey: [...requestKey, "prescription", props.parameters?.id ?? ""],
    enabled: props.parameters !== undefined && props.enabled !== false,
    queryFn: () => readPrescription(props.parameters?.id ?? ""),
  })
}

export function useCreatePrescription() {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: async ({ input, locale }: { input: CreatePrescriptionInput, locale: AppLocale }) => {
      const prescription = await createPrescriptionRecord(input, locale)
      recordedAlert(locale)
      return prescription
    },
    onSuccess: async (prescription: Prescription) => {
      queryClient.setQueryData([...requestKey, "prescription", prescription.id], prescription)
      await queryClient.invalidateQueries({ queryKey: requestKey })
    },
  })
}

export function useCancelPrescription() {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: async ({ prescriptionId, locale }: { prescriptionId: string, locale: AppLocale }) => {
      const prescription = await cancelPrescriptionRecord(prescriptionId)
      recordedAlert(locale)
      return prescription
    },
    onSuccess: async (prescription: Prescription) => {
      queryClient.setQueryData([...requestKey, "prescription", prescription.id], prescription)
      await queryClient.invalidateQueries({ queryKey: requestKey })
    },
  })
}

export function useReferral(props: {
  parameters?: { id: string, locale: AppLocale },
  enabled?: boolean,
}) {
  return useQuery({
    queryKey: [...requestKey, "referral", props.parameters?.id ?? ""],
    enabled: props.parameters !== undefined && props.enabled !== false,
    queryFn: () => readReferral(props.parameters?.id ?? ""),
  })
}

export function useCreateReferral() {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: async ({ input, locale }: { input: CreateReferralInput, locale: AppLocale }) => {
      const referral = await createReferralRecord(input, locale)
      recordedAlert(locale)
      return referral
    },
    onSuccess: async (referral: Referral) => {
      queryClient.setQueryData([...requestKey, "referral", referral.id], referral)
      await queryClient.invalidateQueries({ queryKey: requestKey })
    },
  })
}

export function useCancelReferral() {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: async ({ referralId, locale }: { referralId: string, locale: AppLocale }) => {
      const referral = await cancelReferralRecord(referralId)
      recordedAlert(locale)
      return referral
    },
    onSuccess: async (referral: Referral) => {
      queryClient.setQueryData([...requestKey, "referral", referral.id], referral)
      await queryClient.invalidateQueries({ queryKey: requestKey })
    },
  })
}

export function useSpecializations(props: {
  parameters?: { search: string, locale: AppLocale },
  enabled?: boolean,
}) {
  return useQuery({
    queryKey: ["local", "specializations", props.parameters?.locale ?? "", props.parameters?.search ?? ""],
    enabled: props.parameters !== undefined && props.enabled !== false,
    queryFn: (): SearchSpecialization[] => specializations(
      props.parameters?.locale ?? "de-DE",
      props.parameters?.search ?? "",
    ),
  })
}

export type { PatientProfileSummary }
