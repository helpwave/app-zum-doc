import { useAzdTheme } from "@/hooks/useAzdTheme"
import { useAppTranslation } from "@/hooks/useAppTranslation"
import { hrefForRequest } from "@/lib/request-routes"
import {
  appointmentChatCommandName,
  appointmentChatDetail,
  type StructuredCardMessage,
} from "@app-zum-doc/core/api"
import {
  Button,
  ChatMessageBubble,
  ThemedIcon,
  ThemedText,
} from "@helpwave/hightide-native/components"
import { useRouter } from "expo-router"
import { CalendarDays } from "lucide-react-native"
import { View } from "react-native"

type StructuredCardProps = {
  message: StructuredCardMessage
  onAction?: (actionId: string) => void
  pendingActionIds?: string[]
}

export function StructuredCard({
  message,
  onAction,
  pendingActionIds = [],
}: StructuredCardProps) {
  const t = useAppTranslation()
  const router = useRouter()
  const { theme } = useAzdTheme()
  const tonalPrimary = theme.semantics.coloringColorVariant({colorPair: theme.colors.primary, variant: "tonal"})
  const showActions =
    !message.selectedActionId && message.actions && message.actions.length > 0
  const hasPendingAction = pendingActionIds.length > 0
  const update = t("appointmentChatUpdate", {
    command: appointmentChatCommandName(message.command ?? message.title),
  })
  const detail = appointmentChatDetail(message.command) || message.detail
  const requestId = message.requestId

  return (
    <ChatMessageBubble
      direction={message.direction}
      timestamp={message.time}
    >
      <View style={{flexDirection: "column", gap: theme.spacing.md}}>
        <View style={{flexDirection: "row", alignItems: "center", gap: theme.spacing.md}}>
          <View
            style={{
              backgroundColor: tonalPrimary.color,
              borderRadius: theme.borderRadius.md,
              height: theme.semantics.container.md.size,
              width: theme.semantics.container.md.size,
              justifyContent: "center",
              alignItems: "center",
            }}
          >
            <ThemedIcon color={tonalPrimary.onColor} icon={CalendarDays} size={theme.icongraphy.sizes.md}/>
          </View>
          <View style={{flexDirection: "column", gap: theme.spacing.xs}}>
            <ThemedText style={{...theme.typography.body.lg, fontWeight: theme.fontWeights.semibold}}>{t("appointmentTitle")}</ThemedText>
            <ThemedText appearance="description">{update}</ThemedText>
          </View>
        </View>
        {detail.length > 0 && (
          <ThemedText appearance="description" style={{ ...theme.typography.body.sm }}>
            {detail}
          </ThemedText>
        )}
        {requestId != null && requestId.length > 0 && (
          <Button
            color={theme.colors.primary}
            variant="tonal"
            onPress={() => {
              router.push(hrefForRequest({ id: requestId, kind: "appointment" }))
            }}
          >
            {t("openAppointmentRequest")}
          </Button>
        )}
        {showActions && (
          <View style={{flexDirection: "row", alignItems: "flex-end", gap: theme.spacing.md }}>
            {message.actions!.map((action) => {
              const isMainAction = action.id === message.mainActionId

              return (
                <Button
                  key={action.id}
                  color={theme.colors.primary}
                  variant={isMainAction ? "filled" : "tonal"}
                  disabled={hasPendingAction && !pendingActionIds.includes(action.id)}
                  isProcessing={pendingActionIds.includes(action.id)}
                  onPress={() => {
                    onAction?.(action.id)
                  }}
                  style={{ flex: 1 }}
                >
                  {action.label}
                </Button>
              )
            })}
          </View>
        )}
      </View>
    </ChatMessageBubble>
  )
}
