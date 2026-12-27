# Message relay

The message relay forwards sealed group messages between a practice and patient devices. Source lives in `services/ee2e-message-relay`. It speaks a small binary protocol over TCP and keeps group membership in Postgres.

## Purpose

Once a patient and a practice share a group, chat should move without either side calling the other's HTTP API.

- A connection starts as a portal or as a device.
- The portal publishes a group, its epoch, and its members.
- Members send sealed messages. The relay forwards each one to the other members of that group.
- A grant carries the welcome material a new device needs to join.
- The relay stores membership so a member can reconnect. It does not read message contents.

## How it fits

Patient apps connect here as devices. The [portal](portal.md) connects here as the practice. That is the live path for chat after the first contact, which still goes through the [inbox server](inbox-server.md). The [practice dashboard](practice-dashboard.md) does not open the relay itself. It reads and sends chat through the portal, and the portal is the relay endpoint for the practice. The phone app opens this connection with a TCP socket. The browser app opens the same subscribe path as a WebSocket. The relay never accepts a patient message on behalf of the portal's HTTP API.
