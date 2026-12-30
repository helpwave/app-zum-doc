import { KeyValueTable } from "@/components/key-value-table"
import { useAppTranslation } from "@/hooks/useAppTranslation"
import {
  formatPatientDateOfBirth,
  hasPersonalInformation,
  type AppLocale,
  type PatientProfileSummary,
} from "@app-zum-doc/core/api"

type CommunicationIdentity = Pick<PatientProfileSummary, "firstName" | "lastName" | "dateOfBirth">

function hasText(value: string | undefined): boolean {
  return (value?.trim().length ?? 0) > 0
}

function hasBirthDate(value: Date | undefined): boolean {
  return value != null && !Number.isNaN(value.getTime())
}

export function isCommunicationIdentityComplete(
  profile: CommunicationIdentity | undefined,
): boolean {
  if (profile == null) {
    return false
  }
  return hasPersonalInformation({
    firstName: profile.firstName,
    lastName: profile.lastName,
    birthDate: profile.dateOfBirth,
  })
}

export function CommunicationIdentityTable({
  profile,
  locale,
}: {
  profile: CommunicationIdentity | undefined
  locale: AppLocale
}) {
  const t = useAppTranslation()
  const firstNameMissing = !hasText(profile?.firstName)
  const lastNameMissing = !hasText(profile?.lastName)
  const birthDateMissing = !hasBirthDate(profile?.dateOfBirth)

  return (
    <KeyValueTable
      rows={[
        {
          key: t("firstName"),
          value: firstNameMissing ? t("missing") : profile?.firstName.trim() ?? "",
          missing: firstNameMissing,
        },
        {
          key: t("lastName"),
          value: lastNameMissing ? t("missing") : profile?.lastName.trim() ?? "",
          missing: lastNameMissing,
        },
        {
          key: t("dateOfBirth"),
          value: birthDateMissing || profile == null
            ? t("missing")
            : formatPatientDateOfBirth(profile.dateOfBirth, locale),
          missing: birthDateMissing,
        },
      ]}
    />
  )
}
