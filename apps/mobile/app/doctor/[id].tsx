import {
  DoctorDetailHero,
  DoctorOfficeContactSections,
  DoctorRequestsSection,
  OpeningHoursSection,
} from "@/components/doctor-detail-sections"
import { ConfirmationModal } from "@/components/confirmation-modal"
import { QueryState } from "@/components/query-state"
import { queryClient } from "@/lib/query-client"
import {
  isRecentCommunicationRequest,
  latestCommunicationRequest,
} from "@/lib/database/communication-requests"
import { practiceGroupId, requestCommunicationPermission } from "@/lib/mls/office"
import { hrefForRequest } from "@/lib/request-routes"
import { Snackbar } from "@/components/snackbar"
import { useAppTranslation } from "@/hooks/useAppTranslation"
import { useAzdTheme } from "@/hooks/useAzdTheme"
import { isMyDoctorsOffice, toAppLocale } from "@app-zum-doc/utils/api"
import { useAddMyDoctor, useDoctorsOffice, useHomeSummary, useMyDoctors, useRemoveMyDoctor } from "@app-zum-doc/utils/hooks"
import { useLocalization } from "@helpwave/hightide-native/global-contexts"
import { useLocalSearchParams, useRouter, type Href } from "expo-router"
import { useCallback, useState } from "react"
import { ScrollView, View } from "react-native"

export default function DoctorDetailScreen() {
  const t = useAppTranslation()
  const { theme } = useAzdTheme()
  const { id } = useLocalSearchParams<{ id: string }>()
  const doctorsOfficeId = typeof id === "string" ? id : null
  const { locale: localizationLocale } = useLocalization()
  const locale = toAppLocale(localizationLocale)
  const router = useRouter()
  const officeQuery = useDoctorsOffice({
    parameters: doctorsOfficeId === null ? undefined : {
      id: doctorsOfficeId,
      locale,
    }
  })
  const myDoctorsQuery = useMyDoctors()
  const homeQuery = useHomeSummary({ parameters: { locale } })
  const addMyDoctor = useAddMyDoctor()
  const removeMyDoctor = useRemoveMyDoctor()
  const office = officeQuery.data
  const isMyDoctor =
    myDoctorsQuery.data && doctorsOfficeId != null
      ? isMyDoctorsOffice(myDoctorsQuery.data, doctorsOfficeId)
      : false
  const doctorRequests = (homeQuery.data?.recentRequests ?? []).filter(
    (request) => request.doctorsOffice.id === doctorsOfficeId,
  )
  const [snackbarMessage, setSnackbarMessage] = useState<string | null>(null)
  const [isOpen, setIsOpen] = useState(false)
  const [isStartingChat, setIsStartingChat] = useState(false)
  const [infoModal, setInfoModal] = useState<{ title: string, message: string } | null>(null)
  const [chatDialog, setChatDialog] = useState<"ask" | "pending">("ask")
  const [isChatDialogOpen, setIsChatDialogOpen] = useState(false)
  const dismissSnackbar = useCallback(() => {
    setSnackbarMessage(null)
  }, [])
  const openChat = useCallback(async () => {
    if (office === undefined || isStartingChat) {
      return
    }
    setIsStartingChat(true)
    const groupId = await practiceGroupId(office.id, office.name).catch(() => undefined)
    if (groupId === undefined) {
      setSnackbarMessage(t("errorTitle"))
      setIsStartingChat(false)
      return
    }
    if (groupId !== null) {
      const didInvalidate = await queryClient
        .invalidateQueries({ queryKey: ["office"] })
        .then(() => true, () => false)
      setIsStartingChat(false)
      if (didInvalidate) {
        router.push({
          pathname: "/chat/[id]",
          params: { id: groupId },
        })
      } else {
        setSnackbarMessage(t("errorTitle"))
      }
      return
    }
    const requestedAt = await latestCommunicationRequest(office.id).catch(() => undefined)
    if (requestedAt === undefined) {
      setSnackbarMessage(t("errorTitle"))
      setIsStartingChat(false)
      return
    }
    setChatDialog(
      requestedAt !== null && isRecentCommunicationRequest(requestedAt) ? "pending" : "ask",
    )
    setIsChatDialogOpen(true)
    setIsStartingChat(false)
  }, [isStartingChat, office, router, setIsChatDialogOpen, t])
  
  const askCommunicationPermission = useCallback(() => {
    if (office === undefined) {
      return
    }
    setIsStartingChat(true)
    requestCommunicationPermission(office.id, office.name).catch(() => {
      setSnackbarMessage(t("errorTitle"))
    }).finally(() => {
      setIsStartingChat(false)
    })
  }, [office, t])

  return (
    <View
      style={[
        { 
          flex: 1,
          backgroundColor: theme.colors.background.color
        },
      ]}
    >
      <QueryState
        isPending={officeQuery.isPending}
        isError={officeQuery.isError}
        error={officeQuery.error}
        onRetry={() => {
          officeQuery.refetch()
        }}
        loadingLabel={t("loadingDoctor")}
      >
        {office ? (
          <ScrollView
            contentContainerStyle={[
              { flexGrow: 1 },
              { paddingBottom: theme.spacing.xl },
            ]}
            showsVerticalScrollIndicator={false}
          >
            <DoctorDetailHero
              office={office}
              isMyDoctor={isMyDoctor}
              isAddingDoctor={addMyDoctor.isPending}
              isRemovingDoctor={removeMyDoctor.isPending}
              onRemoveDoctor={() => {
                removeMyDoctor.mutate({ doctorsOfficeId: office.id }, {
                  onError: () => {
                    setSnackbarMessage(t("errorTitle"))
                  },
                })
              }}
              onAddDoctor={() => {
                addMyDoctor.mutate({ doctorsOfficeId: office.id }, {
                  onError: () => {
                    setSnackbarMessage(t("errorTitle"))
                  },
                })
              }}
              onMessage={() => {
                void openChat()
              }}
              isStartingChat={isStartingChat}
              onQuickActionPress={(actionId) => {
                if (actionId === "appointment") {
                  router.push({
                    pathname: "/requests/appointment/create",
                    params: { doctorId: office.id },
                  } as Href)
                  return
                }
                if (actionId === "prescription") {
                  router.push({
                    pathname: "/requests/prescription/create",
                    params: { doctorId: office.id },
                  } as Href)
                  return
                }
                if (actionId === "referral") {
                  router.push({
                    pathname: "/requests/referral/create",
                    params: { doctorId: office.id },
                  } as Href)
                }
              }}
            />

            <View
              style={{
                padding: theme.spacing.lg,
                gap: theme.spacing.lg,
              }}
            >
              {isMyDoctor && doctorRequests.length > 0 ? (
                <DoctorRequestsSection
                  requests={doctorRequests.slice(0, 3)}
                  onShowAll={() => {
                    router.push({
                      pathname: "/requests",
                      params: { doctorId: office.id },
                    })
                  }}
                  onRequestPress={(requestId) => {
                    const request = doctorRequests.find((item) => item.id === requestId)
                    if (!request) {
                      return
                    }
                    router.push(hrefForRequest(request))
                  }}
                />
              ) : null}
              <OpeningHoursSection
                openingHours={office.openingHours}
                note={office.openingHoursNote}
              />
              <DoctorOfficeContactSections
                office={office}
                onServicesPress={() => {
                  setInfoModal({
                    title: t("ourServices"),
                    message: t("servicesSoon"),
                  })
                  setIsOpen(true)
                }}
                onOffersPress={() => {
                  setInfoModal({
                    title: t("furtherOffers"),
                    message: t("offersSoon"),
                  })
                  setIsOpen(true)
                }}
              />
            </View>
          </ScrollView>
        ) : null}
      </QueryState>
      <Snackbar message={snackbarMessage} onDismiss={dismissSnackbar} />
      <ConfirmationModal
        isOpen={isOpen}
        onIsOpenChange={setIsOpen}
        title={infoModal?.title ?? ""}
        message={infoModal?.message ?? ""}
      />
      <ConfirmationModal
        isOpen={isChatDialogOpen}
        onIsOpenChange={setIsChatDialogOpen}
        title={chatDialog === "pending" ? t("communicationRequestPendingTitle") : t("communicationPermissionTitle")}
        message={chatDialog === "pending" ? t("communicationRequestPendingMessage") : t("communicationPermissionMessage")}
        confirmLabel={chatDialog === "ask" ? t("askCommunicationPermission") : undefined}
        cancelLabel={chatDialog === "ask" ? t("cancel") : undefined}
        onConfirm={() => {
          if (chatDialog === "ask") {
            askCommunicationPermission()
          }
        }}
      />
    </View>
  )
}
