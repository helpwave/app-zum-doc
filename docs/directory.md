# Directory

The directory is the public registry of practices. Source lives in `services/directory`. It is a service with its own Postgres database.

## Purpose

Patients need a way to find a practice and the key for its mailbox without asking that practice's portal.

- A practice record holds an id, a display name, an address, and the inbox public key.
- Search is by name, with pages of hits.
- A single practice can be read by id.
- Registration creates or updates that record.

## How it fits

Each [portal](portal.md) registers itself here when it starts, including the public key of its inbox. The [App zum Doc app](app-zum-doc-app.md) searches this service to find offices. The [browser frame](app-zum-doc-browser-frame.md) reads the one office its website is embedding. Both use the inbox public key to seal a message, then post that ciphertext to the [inbox server](inbox-server.md). Neither opens a connection to the portal that registered the row.
