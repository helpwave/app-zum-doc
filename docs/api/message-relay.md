# Message relay API

Source: `services/ee2e-message-relay`. The relay keeps groups, welcomes, and ciphertext in Postgres. It does not decrypt payloads.

Two listeners share that state.

- HTTP on `RELAY_HTTP_ADDR` (default `127.0.0.1:7405`). Request bodies and return values are JSON. Ids in paths and in JSON are 32 hex characters, the 16 raw bytes. `welcome` and `message` are standard base64. When `APP_ENV` is `development`, responses allow any origin and the methods GET, POST, DELETE, and OPTIONS.
- TCP on `RELAY_ADDR` (default `127.0.0.1:7400`). Every frame is length-prefixed JSON. A connection starts with one `Hello`.

An error body is `{ "error": code }`. `malformed` is 400, `not_found` is 404, `stale_epoch` is 409, and `unavailable` is 503.

| Method | Authorization | Path | Function | Body | Return |
| --- | --- | --- | --- | --- | --- |
| GET | Public | `/health` | Reports that the relay process is up. | — | `Health` |
| POST | Public | `/groups` | Creates a group for the owner at the given epoch and returns its id. The group starts with no members. | `GroupCreate` | `GroupCreated` |
| POST | Public | `/groups/{group}/members` | Adds one member to a known group. When `epoch` is present, it replaces the group epoch. | `GroupMember` | `Ok` |
| DELETE | Public | `/groups/{group}/members` | Removes one member from a known group. | `GroupMember` | `Ok` |
| POST | Public | `/groups/{group}/welcomes` | Stores one welcome for a device in a known group. If that device is subscribed, the welcome is also written on that socket. The stored welcome stays until the device deletes it. | `WelcomeCreate` | `Ok` |
| POST | Public | `/groups/{group}/message` | Stores a ciphertext for a known group, assigns the next per-group sequence number, and fans it out to the connected owner and members. The epoch must match the group. Any caller may post. Membership is not checked. | `GroupMessage` | `PostedMessage` |
| GET | Public | `/devices/{device}/welcomes` | Returns welcomes stored for that device. | — | `DeviceWelcomes` |
| DELETE | Public | `/devices/{device}/welcomes/{group}` | Removes the stored welcome for that device and group. | — | `Ok` |
| GET | Public | `/devices/{device}/messages` | Returns stored ciphertext for groups that include that device as a member or as the owner. `after` is a message id. The page holds at most 200 items, ordered by id. | — | `DeviceMessages` |
| GET | Public | `/devices/{device}/messages/subscribe` | Takes over the connection. A plain GET answers `200` and `Content-Type: application/octet-stream`, then the socket is the framed stream below. A WebSocket upgrade on the same path answers `101` and then carries those frames in binary messages. | — | `RelayFrames` |

## Subscribe socket

The response headers end the HTTP request. The rest of the socket uses the same length-prefixed JSON frames as the TCP listener. Native clients open this path with a TCP socket. Browser clients open it as a WebSocket and send each length-prefixed frame as one binary message.

The server writes each stored welcome as a `Grant` and leaves it stored. Later welcomes and messages for that device arrive as `Grant` and `Item` frames while the socket stays open. The client may write `Message` frames for this device. Those frames still require the sender to be the group owner or a member, and the epoch must match. When the socket closes, the device is offline. Welcomes stay stored until `DELETE /devices/{device}/welcomes/{group}`.

## TCP frames

A TCP connection starts with `Hello`. `Group` and `Grant` require the portal role. `Message` requires the sender to be the group owner or a member, and the epoch must match. A `Grant` for a device that is not connected is rejected with `not_found` and is not stored. Use the HTTP welcome route to keep a welcome for an offline device.

| Frame | Who may send it | What it does | Reply |
| --- | --- | --- | --- |
| `Hello` | Portal or device | Registers the 16-byte id for this connection. | `Ack` |
| `Group` | Portal | Publishes the group epoch and its member devices. | `Ack` |
| `Grant` | Portal | Pushes welcome material to a connected device. | `Ack` |
| `Message` | Owner or member | Stores a ciphertext and pushes an `Item` to the other connected members. | `Ack` |

The server pushes `Item` and `Grant`. It answers a request with `Ack` or `Err`.

## Types

### Health

`ok` is `true`.

### Ok

`ok` is `true`.

### PostedMessage

`ok` is `true`. `sequenceNumber` is the per-group sequence, starting at 1. `epoch` is the epoch stored with the ciphertext. `sender` is 32 hex characters. `serverReceivedAt` is the relay receive time in unix milliseconds.

### GroupCreate

`owner` is 32 hex characters. `epoch` is the group epoch.

### GroupCreated

`id` is the new group id, 32 hex characters.

### GroupMember

`member` is 32 hex characters. On `POST`, `epoch` may replace the group epoch.

### WelcomeCreate

`device` is 32 hex characters. `epoch` is the group epoch. `welcome` is standard base64 and is not empty.

### GroupMessage

`sender` is 32 hex characters. `epoch` must equal the epoch stored for the group. `message` is standard base64, not empty, and at most 262144 bytes after decoding.

### DeviceWelcomes

`items` is an array of `DeviceWelcome`.

### DeviceWelcome

`group` is 32 hex characters. `epoch` is the group epoch. `welcome` is standard base64.

### DeviceMessages

`items` is an array of `DeviceMessage`.

### DeviceMessage

`id` is the global pull cursor. `group` is 32 hex characters. `epoch` is the epoch stored with the ciphertext. `sequenceNumber` is the per-group sequence. `sender` is 32 hex characters. `serverReceivedAt` is the relay receive time in unix milliseconds. `message` is standard base64.

### RelayFrames

Length-prefixed JSON. Each frame is a `u32` big-endian length followed by one JSON object with a `t` tag. Byte fields are arrays of integers from 0 to 255.

### Hello

`t` is `hello`. `role` is `portal` or `device`. `id` is 16 bytes.

### Group

`t` is `group`. `group` is 16 bytes. `epoch` is the group epoch. `members` is a non-empty list of 16-byte device ids.

### Grant

`t` is `grant`. `device` and `group` are 16 bytes. `epoch` is the group epoch. `welcome` is the welcome bytes.

### Message

`t` is `message`. `group` is 16 bytes. `epoch` must match the group. `msg` is the ciphertext, not empty, and at most 262144 bytes.

### Item

`t` is `item`. `group` is 16 bytes. `msg` is the ciphertext. `epoch` is the epoch stored with the ciphertext. `sequence_number` is the per-group sequence. `sender` is 16 bytes. `server_received_at` is the relay receive time in unix milliseconds. The relay pushes this to connected peers. It is not a request.

### Ack

`t` is `ack`.

### Err

`t` is `err`. `code` is `malformed`, `not_found`, `stale_epoch`, `not_member`, or `unavailable`.
