# App zum Doc app

The App zum Doc app is the patient client for iOS and Android. Source lives in `apps/mobile`. It is an Expo app (`de.helpwave.appzumdoc`) and is the product patients install from the stores or F-Droid.

The app does not communicate with the [portals](portal.md). It reads the doctor's offices from the [directory](directory.md). To communicate with an office it sends messages to the [inbox server](inbox-server.md) and the [message relay](message-relay.md).

## Purpose

Patients use it to reach a doctor's office from their own phone.

- Read offices from the directory and open a profile.
- Send an appointment, prescription, or referral request as a message to that office.
- Read and send chat with the office through the inbox and the message relay.
- Keep personal information and a medication list, including a scan of a package barcode.
- Hold the device key pair on the phone. The private key is not sent to the host.
- Register one user and one device with the message relay on MLS startup, persist the assigned ids, fetch a relay-issued patient credential bound to that user id, and send both ids in a pairing request. Only the requesting device receives the welcome.
- Verify the practice certificate chain, role, user id, and MLS key in the welcome before joining. Chat, acknowledgements, and appointment commands stay application payloads and do not resend the credential.
- Keep the relay user and device secrets in the message manager. The JavaScript relay identity holds only the public user id and device id. The manager signs each outbound relay message with both secrets.
- Persist the local user id in message storage. Restore writes that id. Reads and writes that need it throw `MessageStorageError` when it is missing.
- Keep non-sensitive manager state in message storage: group profiles, the relay cursor, and a pending communication request. Secrets stay in the high confidentiality store.

Home, chat, and profile are the three main tabs. Request flows, doctor search, medication, and a single conversation open as further screens.

## How it fits

Office name, address, and inbox public key come from the directory. The app seals what the patient sends and posts it to that office's inbox, or forwards it through the message relay once a conversation exists. The office's portal is what receives those messages on the practice side. The app never opens a connection to it. Medication name and PZN lookup go to [medication search](medication-search.md). Local records sit in an encrypted database on the device.
