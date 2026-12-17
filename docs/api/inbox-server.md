# Inbox server API

HTTP service. Source: `services/inbox-server`. Callers address an inbox by its id. The server stores the encrypted JSON message and does not read it. Messages cannot be marked as read. Request bodies and return values are JSON.

| Method | Authorization | Path | Function | Body | Return |
| --- | --- | --- | --- | --- | --- |
| GET | Public | `/health` | Reports that the inbox process is up. | — | `Health` |
| POST | Public | `/v1/inboxes/{inbox}/messages` | Stores one encrypted message for that inbox and notifies live subscribers. The body is the encrypted message, including `encryption.keyId`. | `InboxEncryptedMessage` | `InboxMessage` |
| GET | Portal | `/v1/inboxes/{inbox}/messages` | Lists messages in that inbox. `fromId` skips already seen ids. `pageSize` limits the page. | — | `MessagePage` |
| GET | Portal | `/v1/inboxes/{inbox}/messages/{id}` | Returns one stored message by id. | — | `InboxMessage` |
| GET | Portal | `/v1/inboxes/{inbox}/subscribe` | Opens a stream of messages for that inbox. `fromId` replays messages after that id first. | — | `InboxMessage` |

## Types

### Health

### InboxEncryptedMessage

`version` is `1`. `encryption.algorithm` is `HPKE-X25519-HKDF-SHA256-AES256GCM`. `encryption.keyId` is the id published with the practice. `encryption.encapsulatedKey` and `cipherText` are standard base64.

### InboxMessage

`message` is the encrypted message. `serverReceiveDate` is the time the server stored it.

### MessagePage

When `APP_ENV` is `development`, every response also allows any origin, the methods GET, POST, and OPTIONS, and the `content-type` header.
