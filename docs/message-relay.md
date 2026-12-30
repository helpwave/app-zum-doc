# Message relay

The message relay forwards sealed group messages between a practice and patient devices. Source lives in `services/ee2e-message-relay`. It speaks a small binary protocol over TCP and keeps users, devices, and group membership in Postgres.

## Purpose

Once a patient and a practice share a group, chat should move without either side calling the other's HTTP API.

- A user registers with one device. The relay assigns the user id and the device id.
- A patient registers with `{ userPublicKey, devicePublicKey }` and receives role `patient`. A practice sends the same body plus a one-time grant token. The relay stores the role on the user.
- After registration, a client proves ownership of the user key and sends its MLS signature public key. The relay issues a leaf certificate for the stored user id and stored role, plus the relay CA certificate.
- Group owner, members, and message senders are user ids.
- A device pulls and subscribes with its device id. Welcomes stay keyed by device id.
- Members send sealed messages signed by both the user key and the device key. The patient message manager holds those secrets and signs each outbound message. The JavaScript relay identity holds only the public user id and device id. The relay stores the sender as the user id.
- Chat, acknowledgements, and appointment commands stay MLS application payloads. The issued credential stays in the KeyPackage, welcome, and later MLS state.
- A grant carries the welcome material a new device needs to join.
- The relay stores membership so a member can reconnect. It does not read message contents.

## How it fits

Patient apps register with the relay, fetch a patient credential, then connect here as devices. The [portal](portal.md) registers the practice with its grant file, fetches a practice credential, and uses the practice user id as group owner and message sender, and the practice device id for pull. That is the live path for chat after the first contact, which still goes through the [inbox server](inbox-server.md). Pairing sends the patient user id and the requesting device id. The portal adds that user as a member and posts one welcome for that device. The [practice dashboard](practice-dashboard.md) does not open the relay itself. It reads and sends chat through the portal, and the portal is the relay endpoint for the practice. The phone app opens this connection with a TCP socket. The browser app opens the same subscribe path as a WebSocket. The relay never accepts a patient message on behalf of the portal's HTTP API.
