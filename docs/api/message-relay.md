# Message relay API

Source: `services/ee2e-message-relay`. The relay keeps users, devices, groups, welcomes, and ciphertext in Postgres. It does not decrypt payloads.

Two listeners share that state.

- HTTP on `RELAY_HTTP_ADDR` (default `127.0.0.1:7405`). Request bodies and return values are JSON. Ids in paths and in JSON are 32 hex characters, the 16 raw bytes. Public keys and signatures are standard base64. `welcome` and `message` are standard base64. When `APP_ENV` is `development`, responses allow any origin and the methods GET, POST, DELETE, and OPTIONS.
- TCP on `RELAY_ADDR` (default `127.0.0.1:7400`). Every frame is length-prefixed JSON. A connection starts with one `Hello`.

An error body is `{ "error": code }`. `malformed` is 400, `not_found` is 404, `not_member` and `invalid_signature` are 403, `stale_epoch` and `conflict` are 409, and `unavailable` is 503.

| Method | Authorization | Path | Function | Body | Return |
| --- | --- | --- | --- | --- | --- |
| GET | Public | `/health` | Reports that the relay process is up. | — | `Health` |
| POST | Public | `/users` | Registers one user and one device. The relay assigns both ids after checking that neither public key is already stored. A taken key is `conflict`. Without a grant the role is `patient`. With a valid unused grant the role is `practice` and the grant is marked used. | `UserCreate` | `UserCreated` |
| POST | Public | `/credentials` | Issues a leaf certificate for the stored user id and stored role. The request proves ownership of the user key and names the MLS signature public key. | `CredentialCreate` | `CredentialIssued` |
| POST | Public | `/groups` | Creates a group for the owner user at the given epoch and returns its id. The owner must already exist. The group starts with no members. | `GroupCreate` | `GroupCreated` |
| POST | Public | `/groups/{group}/members` | Adds one user to a known group. The user must already exist. When `epoch` is present, it replaces the group epoch. | `GroupMember` | `Ok` |
| DELETE | Public | `/groups/{group}/members` | Removes one user from a known group. | `GroupMember` | `Ok` |
| POST | Public | `/groups/{group}/welcomes` | Stores welcomes keyed by device id. Each device must belong to a user who is the group owner or a member. If that device is subscribed, the welcome is also written on that socket. The stored welcome stays until the device deletes it. | `WelcomeCreate` | `Ok` |
| POST | Public | `/groups/{group}/message` | Stores a ciphertext for a known group after the device belongs to the user, the user is the owner or a member, and both signatures verify. The stored sender is the user id. The epoch must match the group. | `GroupMessage` | `PostedMessage` |
| GET | Public | `/devices/{device}/welcomes` | Returns welcomes stored for that device. | — | `DeviceWelcomes` |
| DELETE | Public | `/devices/{device}/welcomes/{group}` | Removes the stored welcome for that device and group. | — | `Ok` |
| GET | Public | `/devices/{device}/messages` | Resolves the device to its user and returns stored ciphertext for groups where that user is owner or member. `after` is a message id. The page holds at most 200 items, ordered by id. | — | `DeviceMessages` |
| GET | Public | `/devices/{device}/messages/subscribe` | Takes over the connection. A plain GET answers `200` and `Content-Type: application/octet-stream`, then the socket is the framed stream below. A WebSocket upgrade on the same path answers `101` and then carries those frames in binary messages. | — | `RelayFrames` |

## Subscribe socket

The response headers end the HTTP request. The rest of the socket uses the same length-prefixed JSON frames as the TCP listener. Native clients open this path with a TCP socket. Browser clients open it as a WebSocket and send each length-prefixed frame as one binary message.

The server writes each stored welcome as a `Grant` and leaves it stored. Later welcomes and messages for that device arrive as `Grant` and `Item` frames while the socket stays open. The client may write `Message` frames for this device. Those frames require the device id on the frame to match the subscribed device, the user to be the group owner or a member, both signatures to verify, and the epoch to match. When the socket closes, the device is offline. Welcomes stay stored until `DELETE /devices/{device}/welcomes/{group}`.

## TCP frames

A TCP connection starts with `Hello`. `Group` and `Grant` require the portal role. `Message` requires the same membership and signature checks as the HTTP message route, and the epoch must match. A `Grant` for a device that is not connected is rejected with `not_found` and is not stored. Use the HTTP welcome route to keep a welcome for an offline device.

| Frame | Who may send it | What it does | Reply |
| --- | --- | --- | --- |
| `Hello` | Portal or device | Registers the 16-byte id for this connection. A portal Hello uses the practice user id. A device Hello uses the device id. | `Ack` |
| `Group` | Portal | Publishes the group epoch and its member user ids. | `Ack` |
| `Grant` | Portal | Pushes welcome material to a connected device. | `Ack` |
| `Message` | Owner or member | Stores a ciphertext and pushes an `Item` to the other connected devices of those users. | `Ack` |

The server pushes `Item` and `Grant`. It answers a request with `Ack` or `Err`.

## Types

### Health

`ok` is `true`.

### Ok

`ok` is `true`.

### UserCreate

`userPublicKey` and `devicePublicKey` are standard base64 of 32-byte Ed25519 public keys. A practice also sends `grant` with `id`, `expiresAt`, and `signature`. The grant token is signed by the relay CA.

### UserCreated

`userId` and `deviceId` are 32 hex characters.

### CredentialCreate

`userId` is 32 hex characters. `mlsPublicKey` and `userSignature` are standard base64. The signature covers `relay-credential-v1`, the user id, and the MLS public key.

### CredentialIssued

`leaf` and `ca` are standard base64 of the issued leaf certificate and the relay CA certificate. The leaf public key is the MLS signature key. The leaf SAN is `azd:patient:<userId>` or `azd:practice:<userId>`.

### PostedMessage

`ok` is `true`. `sequenceNumber` is the per-group sequence, starting at 1. `epoch` is the epoch stored with the ciphertext. `sender` is the user id, 32 hex characters. `serverReceivedAt` is the relay receive time in unix milliseconds.

### GroupCreate

`owner` is the owner user id, 32 hex characters. `epoch` is the group epoch.

### GroupCreated

`id` is the new group id, 32 hex characters.

### GroupMember

`member` is a user id, 32 hex characters. On `POST`, `epoch` may replace the group epoch.

### WelcomeCreate

`epoch` is the group epoch. `welcomes` is a record whose keys are device ids, 32 hex characters, and whose values are standard base64 welcomes that are not empty.

### GroupMessage

`userId` and `deviceId` are 32 hex characters. `userSignature` and `deviceSignature` are standard base64 of 64-byte Ed25519 signatures. The signed bytes are `relay-message-v1`, then the 16-byte group id, the epoch as 8 big-endian bytes, the user id, the device id, and the ciphertext. `epoch` must equal the epoch stored for the group. `message` is standard base64, not empty, and at most 262144 bytes after decoding.

### DeviceWelcomes

`items` is an array of `DeviceWelcome`.

### DeviceWelcome

`group` is 32 hex characters. `epoch` is the group epoch. `welcome` is standard base64.

### DeviceMessages

`items` is an array of `DeviceMessage`.

### DeviceMessage

`id` is the global pull cursor. `group` is 32 hex characters. `epoch` is the epoch stored with the ciphertext. `sequenceNumber` is the per-group sequence. `sender` is the user id, 32 hex characters. `serverReceivedAt` is the relay receive time in unix milliseconds. `message` is standard base64.

### RelayFrames

Length-prefixed JSON. Each frame is a `u32` big-endian length followed by one JSON object with a `t` tag. Byte fields are arrays of integers from 0 to 255.

### Hello

`t` is `hello`. `role` is `portal` or `device`. `id` is 16 bytes.

### Group

`t` is `group`. `group` is 16 bytes. `epoch` is the group epoch. `members` is a non-empty list of 16-byte user ids.

### Grant

`t` is `grant`. `device` and `group` are 16 bytes. `epoch` is the group epoch. `welcome` is the welcome bytes.

### Message

`t` is `message`. `group` is 16 bytes. `epoch` must match the group. `user_id` and `device_id` are 16 bytes. `user_signature` and `device_signature` are 64 bytes. `msg` is the ciphertext, not empty, and at most 262144 bytes.

### Item

`t` is `item`. `group` is 16 bytes. `msg` is the ciphertext. `epoch` is the epoch stored with the ciphertext. `sequence_number` is the per-group sequence. `sender` is the 16-byte user id. `server_received_at` is the relay receive time in unix milliseconds. The relay pushes this to connected peers. It is not a request.

### Ack

`t` is `ack`.

### Err

`t` is `err`. `code` is `malformed`, `not_found`, `stale_epoch`, `not_member`, `invalid_signature`, or `unavailable`.
