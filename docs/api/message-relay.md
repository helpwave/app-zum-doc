# Message relay API

TCP service. Source: `services/ee2e-message-relay`. A connection starts with one hello frame. Later frames are CBOR on that same connection. Methods in the table are only GET, PUT, POST, and DELETE. Path names the resource the frame addresses.

The relay answers a request with `ack` or `err`. It pushes `item` to the other members of a group when a message is accepted.

| Method | Authorization | Path | Function |
| --- | --- | --- | --- |
| POST | Public | `/devices` | Opens a connection as a patient device. The id is 16 bytes. |
| POST | Portal | `/portals` | Opens a connection as the practice portal. The id is 16 bytes. |
| PUT | Portal | `/groups/{group}` | Publishes the group epoch and its member devices. The portal is the only role that may register a group. |
| POST | Portal | `/groups/{group}/devices/{device}` | Delivers welcome material for that group to a device that is already connected. |
| POST | SelfManaged | `/groups/{group}/messages` | Submits a sealed message. The sender must be the group owner or a listed member, and the epoch must match. |
