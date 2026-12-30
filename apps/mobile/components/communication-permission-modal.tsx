import {
  CommunicationIdentityTable,
  isCommunicationIdentityComplete,
} from "@/components/communication-identity-table"
import { ConfirmationModal } from "@/components/confirmation-modal"
import { useAppTranslation } from "@/hooks/useAppTranslation"
import type { AppLocale, PatientProfileSummary } from "@app-zum-doc/core/api"
import { useRouter, type Href } from "expo-router"

export function CommunicationPermissionModal({
  isOpen,
  onIsOpenChange,
  pending,
  message,
  profile,
  locale,
  onConfirm,
}: {
  isOpen: boolean
  onIsOpenChange: (isOpen: boolean) => void
  pending: boolean
  message: string
  profile: Pick<PatientProfileSummary, "firstName" | "lastName" | "dateOfBirth"> | undefined
  locale: AppLocale
  onConfirm: () => void
}) {
  const t = useAppTranslation()
  const router = useRouter()
  const identityComplete = isCommunicationIdentityComplete(profile)
  const needsProfile = !pending && !identityComplete

  return (
    <ConfirmationModal
      isOpen={isOpen}
      onIsOpenChange={onIsOpenChange}
      title={pending ? t("communicationRequestPendingTitle") : t("communicationPermissionTitle")}
      message={pending ? t("communicationRequestPendingMessage") : message}
      confirmLabel={pending ? undefined : needsProfile ? t("addNow") : t("askCommunicationPermission")}
      cancelLabel={pending ? undefined : t("cancel")}
      onConfirm={() => {
        if (pending) {
          return
        }
        if (needsProfile) {
          router.push("/personal-information" as Href)
          return
        }
        onConfirm()
      }}
    >
      {pending ? null : (
        <CommunicationIdentityTable
          profile={profile}
          locale={locale}
        />
      )}
    </ConfirmationModal>
  )
}
