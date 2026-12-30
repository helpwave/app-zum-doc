import type { Address } from './address'

export type PracticeOnboardingStatus = {
  hasDoctorsOffice: boolean,
}

export type PracticeMyData = {
  name: string,
  address: Address,
  doctorId: string | null,
}

export type CompletePracticeOnboardingInput = {
  name: string,
  address: Address,
  specializationIds: string[],
}
