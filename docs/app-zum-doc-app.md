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

Home, chat, and profile are the three main tabs. Request flows, doctor search, medication, and a single conversation open as further screens.

## How it fits

Office name, address, and inbox public key come from the directory. The app seals what the patient sends and posts it to that office's inbox, or forwards it through the message relay once a conversation exists. The office's portal is what receives those messages on the practice side. The app never opens a connection to it. Medication name and PZN lookup go to [medication search](medication-search.md). Local records sit in an encrypted database on the device.
