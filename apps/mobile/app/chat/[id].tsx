import {
  AzdAvatarImage,
  contactAvatarImage,
} from "@/components/azd-avatar-image"
import { ChatMessageItem } from "@/components/chat-message-item"
import { Composer } from "@/components/composer"
import { QueryState } from "@/components/query-state"
import { useAzdTheme } from "@/hooks/useAzdTheme"
import { useOfficeConversations, useOfficeMessages, useSendOfficeMessage } from "@/hooks/useOfficeChat"
import { useKeyBoard } from "@/hooks/useKeyBoardIsVisible"
import {
  ChatMessageList,
  ChatThreadHeader,
  IconButton
} from "@helpwave/hightide-native/components"
import { useLocalSearchParams, useRouter } from "expo-router"
import { ChevronLeft, Phone } from "lucide-react-native"
import { KeyboardAvoidingView, Platform, View } from "react-native"
import { useSafeAreaInsets } from "react-native-safe-area-context"
import { useAppTranslation } from "../../hooks/useAppTranslation"

export default function ChatThreadScreen() {
  const t = useAppTranslation()
  const { theme } = useAzdTheme()
  const { id } = useLocalSearchParams<{ id: string }>()
  const conversationId = typeof id === "string" ? id : ""
  const insets = useSafeAreaInsets()
  const router = useRouter()

  const officeConversations = useOfficeConversations()
  const officeMessages = useOfficeMessages(conversationId.length > 0 ? conversationId : null)
  const sendOfficeMessage = useSendOfficeMessage()

  const isPending = officeMessages.isPending
  const isError = officeMessages.isError
  const error = officeMessages.error
  const messages = officeMessages.data ?? []

  const refetch = () => {
    void officeMessages.refetch()
    void officeConversations.refetch()
  }

  const user = officeConversations.data?.find((item) => item.id === conversationId)?.user
  const { isVisible: isKeyboardVisible } = useKeyBoard()

  return (
    <KeyboardAvoidingView
      style={{
        flex: 1,
      }}
      behavior={Platform.OS === "ios" ? "padding" : isKeyboardVisible ? "height" : undefined}
    >
      <View
        style={{
          paddingTop: insets.top,
          backgroundColor: theme.colors.surface.color,
        }}
      >
        <ChatThreadHeader
          leftActions={
            <IconButton
              accessibilityLabel={t("back")}
              icon={ChevronLeft}
              size="md"
              variant="foreground"
              color={theme.colors.surfaceInverse}
              onPress={() => router.back()}
            />
          }
          avatar={
            user ? ({
              name: user.name,
              image: contactAvatarImage(user.imageUri, user.name),
              ImageComponent: AzdAvatarImage,
            }) : undefined
          }
          title={user?.name ?? t("tabChats")}
          subtitle={user ? t("practice") : undefined}
          rightActions={
            <IconButton
              accessibilityLabel={t("call")}
              icon={Phone}
              size="md"
              variant="foreground"
            />
          }
        />
      </View>

      <QueryState
        isPending={isPending}
        isError={isError}
        error={error}
        onRetry={refetch}
        loadingLabel={t("loadingMessages")}
      >
        <ChatMessageList style={{ flex: 1 }}>
          {messages.map((item) => (
            <ChatMessageItem
              key={item.id}
              message={item}
            />
          ))}
        </ChatMessageList>
        <Composer
          placeholder={t("messagePlaceholder")}
          onSend={(text) => {
            sendOfficeMessage.mutate({ group: conversationId, text })
          }}
          isSending={sendOfficeMessage.isPending}
          errorMessage={
            sendOfficeMessage.isError
              ? (sendOfficeMessage.error?.message ?? t("errorUnknown"))
              : null
          }
          style={{paddingBottom: isKeyboardVisible ? theme.padding.xl : insets.bottom + theme.padding.md }}
        />
      </QueryState>
    </KeyboardAvoidingView>
  )
}
