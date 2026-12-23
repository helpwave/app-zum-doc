import { desc, eq } from "drizzle-orm"
import type { ConversationPreview, TextMessage } from "@app-zum-doc/core/api"
import { getDatabase } from "@/lib/database/client"
import { decodeJson, encodeJson } from "@/lib/database/json"
import { conversationMessages, conversations, outgoingMessages } from "@/lib/database/schema"

export async function saveConversation(
  preview: ConversationPreview,
  messages: TextMessage[],
  sent: Array<{ id: string, cipher: string, createdAt: number }>,
): Promise<void> {
  const database = await getDatabase()
  const position = preview.lastMessage.time.getTime()
  await database
    .insert(conversations)
    .values({ id: preview.id, position, body: encodeJson(preview) })
    .onConflictDoUpdate({
      target: conversations.id,
      set: { position, body: encodeJson(preview) },
    })
  await database
    .insert(conversationMessages)
    .values({ conversationId: preview.id, body: encodeJson(messages) })
    .onConflictDoUpdate({
      target: conversationMessages.conversationId,
      set: { body: encodeJson(messages) },
    })
  if (sent.length === 0) {
    return
  }
  await database.insert(outgoingMessages).values(sent.map((item) => ({
    id: item.id,
    conversationId: preview.id,
    cipher: item.cipher,
    createdAt: item.createdAt,
  }))).onConflictDoNothing()
}

export async function readConversations(): Promise<ConversationPreview[]> {
  const database = await getDatabase()
  const rows = await database.select().from(conversations).orderBy(desc(conversations.position))
  return rows.map((row) => decodeJson<ConversationPreview>(row.body))
}

export async function readConversationMessages(conversationId: string): Promise<TextMessage[]> {
  const database = await getDatabase()
  const rows = await database
    .select()
    .from(conversationMessages)
    .where(eq(conversationMessages.conversationId, conversationId))
    .limit(1)
  const row = rows[0]
  return row === undefined ? [] : decodeJson<TextMessage[]>(row.body)
}
