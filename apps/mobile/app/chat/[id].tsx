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
  useConversation,
  useMarkConversationRead,
  useMessages,
  useResolveCardAction,
  useSendMessage,
} from "@app-zum-doc/utils/hooks"
import {
  ChatMessageList,
  ChatThreadHeader,
  IconButton
} from "@helpwave/hightide-native/components"
import { useLocalSearchParams, useRouter } from "expo-router"
import { ChevronLeft, Phone } from "lucide-react-native"
import { useEffect, useRef } from "react"
import { KeyboardAvoidingView, Platform, View } from "react-native"
import { useSafeAreaInsets } from "react-native-safe-area-context"
import { useAppTranslation } from "../../hooks/useAppTranslation"

export default function ChatThreadScreen() {
  const t = useAppTranslation()
  const { theme } = useAzdTheme()
  const { id } = useLocalSearchParams<{ id: string }>()
  const conversationId = typeof id === "string" ? id : ""
  const isOfficeGroup = /^[0-9a-f]{32}$/.test(conversationId)
  const insets = useSafeAreaInsets()
  const router = useRouter()
  const markedReadFor = useRef<string | null>(null)

  const conversationQuery = useConversation({ parameters: { conversationId} })
  const messagesQuery = useMessages({ parameters: { conversationId } })
  const officeConversations = useOfficeConversations()
  const officeMessages = useOfficeMessages(isOfficeGroup ? conversationId : null)
  const markRead = useMarkConversationRead()
  const sendMessage = useSendMessage({ conversationId })
  const sendOfficeMessage = useSendOfficeMessage()
  const resolveCard = useResolveCardAction({ conversationId })

  useEffect(() => {
    if (!conversationId || isOfficeGroup || markedReadFor.current === conversationId) {
      return
    }
    markedReadFor.current = conversationId
    markRead.mutate(conversationId)
  }, [conversationId, isOfficeGroup, markRead])

  const isPending = isOfficeGroup
    ? officeMessages.isPending
    : conversationQuery.isPending || messagesQuery.isPending
  const isError = isOfficeGroup
    ? officeMessages.isError
    : conversationQuery.isError || messagesQuery.isError
  const error = isOfficeGroup
    ? officeMessages.error
    : conversationQuery.error ?? messagesQuery.error
  const messages = isOfficeGroup ? (officeMessages.data ?? []) : (messagesQuery.data ?? [])
  const activeSend = isOfficeGroup ? sendOfficeMessage : sendMessage

  const refetch = () => {
    if (isOfficeGroup) {
      void officeMessages.refetch()
      void officeConversations.refetch()
      return
    }
    void conversationQuery.refetch()
    void messagesQuery.refetch()
  }

  const user = isOfficeGroup
    ? officeConversations.data?.find((item) => item.id === conversationId)?.user
    : conversationQuery.data?.user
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
              pendingActionIds={
                resolveCard.isPending && resolveCard.variables?.messageId === item.id
                  ? [resolveCard.variables.actionId]
                  : []
              }
              onCardAction={(messageId, actionId) => {
                resolveCard.mutate({ messageId, actionId })
              }}
            />
          ))}
        </ChatMessageList>
        <Composer
          placeholder={t("messagePlaceholder")}
          onSend={(text) => {
            if (isOfficeGroup) {
              sendOfficeMessage.mutate({ group: conversationId, text })
              return
            }
            sendMessage.mutate(text)
          }}
          isSending={activeSend.isPending}
          errorMessage={
            activeSend.isError
              ? (activeSend.error?.message ?? t("errorUnknown"))
              : null
          }
          style={{paddingBottom: isKeyboardVisible ? theme.padding.xl : insets.bottom + theme.padding.md }}
        />
      </QueryState>
    </KeyboardAvoidingView>
  )
}
