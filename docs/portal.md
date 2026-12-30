# Portal

The portal is the backend for one practice. Source lives in `services/portal`. It stores practice state in Postgres and is the only service the [practice dashboard](practice-dashboard.md) calls.

## Purpose

The practice needs one place that turns sealed patient traffic into requests, patients, and chat, and that serves the dashboard.

- Patients, requests, office profile, conversations, and onboarding live here.
- The dashboard reads that state and updates request status, the office profile, and chat through one call API.
- On startup the portal registers the practice name, address, and inbox public key in the [directory](directory.md).
- It watches its mailbox on the [inbox server](inbox-server.md) and joins the [message relay](message-relay.md) as the practice endpoint.
- On relay startup the portal registers one practice user and one practice device with its one-time grant file, fetches a practice credential for the MLS signer, then uses the user id as group owner and message sender and the device id for pull.
- Before adding a patient, the portal verifies the patient KeyPackage chain to the baked-in root, the leaf MLS key, role `patient`, and the pairing user id.

## How it fits

Patient apps never call the portal. They learn about the practice from the directory, drop the first sealed message in the inbox, and continue chat on the relay. The portal is the practice-side listener on both of those paths. What it accepts shows up in the dashboard. Replies the dashboard sends go back out through the relay or the inbox, still as ciphertext the directory and the mailbox cannot read.
