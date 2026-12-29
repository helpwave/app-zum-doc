import Link from 'next/link'
import { Button, ChatMessageCard } from '@helpwave/hightide'
import {
  appointmentChatCommandName,
  appointmentChatDetail,
  type StructuredCardMessage,
} from '@app-zum-doc/core/api'
import { useAdministrationTranslation } from '@/i18n/useAdministrationTranslation'

export function RequestChatMessages({
  message,
}: {
  message: StructuredCardMessage,
}) {
  const t = useAdministrationTranslation()
  const requestId = message.requestId
  const update = t('appointmentChatUpdate', {
    command: appointmentChatCommandName(message.command ?? message.title),
  })
  const detail = appointmentChatDetail(message.command) || (
    message.detail.startsWith('appt.') ? '' : message.detail
  )

  return (
    <ChatMessageCard
      direction={message.direction}
      title={t('appointmentTitle')}
      subtitle={update}
      actions={requestId ? (
        <Link href={`/requests/appointment?requestId=${encodeURIComponent(requestId)}`}>
          <Button
            type="button"
            color="primary"
            coloringStyle="text"
            className="!min-w-0"
          >
            {t('openAppointmentRequest')}
          </Button>
        </Link>
      ) : undefined}
    >
      {detail.length > 0 && (
        <div className="flex-col-1">
          <span className="text-description">{detail}</span>
        </div>
      )}
    </ChatMessageCard>
  )
}
