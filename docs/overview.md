# App zum Doc

## Architecture

```mermaid
flowchart LR
  app[App zum Doc app]
  frame[Browser frame]
  dashboard[Practice dashboard]
  directory[Directory]
  inbox[Inbox server]
  relay[Message relay]
  medication[Medication search]
  portal[Portal]

  app --> directory
  app --> inbox
  app --> relay
  relay --> app
  app --> medication

  frame --> directory
  frame --> inbox

  dashboard --> portal

  portal --> directory
  portal --> inbox
  portal --> relay
  relay --> portal
```

App zum Doc is an end-to-end encrypted channel between a patient and a practice. Patients book appointments and send structured requests. Practices handle those requests from a dashboard. The services store ciphertext, route sealed messages, and publish the practice directory and the medication catalog. Hosts do not hold a key that can read message contents.

## Apps

| Name | Purpose |
| --- | --- |
| [App zum Doc app](app-zum-doc-app.md) | <ul><li>Patient client for iOS and Android</li><li>Appointments, prescriptions, referrals, chat, and a personal medication list</li><li>Keys and message contents stay on the device</li></ul> |
| [App zum Doc browser frame](app-zum-doc-browser-frame.md) | <ul><li>Iframe a doctor's office embeds in its website</li><li>Loads that one office from the directory</li><li>One-off request with full name, email, and date of birth, without validating the patient</li></ul> |
| [Practice dashboard](practice-dashboard.md) | <ul><li>Web app for the practice</li><li>Overview of today's work, open requests, patients, and chat</li><li>Practice profile, opening hours, and onboarding</li></ul> |

## Design

Who uses each app, what they are trying to do, and the situation they are in.

| App | Design |
| --- | --- |
| Web iframe | [Who, what, and context](design/web-iframe.md) |
| Mobile app | [Who, what, and context](design/mobile-app.md) |
| Practice dashboard | [Who, what, and context](design/practice-dashboard.md) |

## Services

| Name | Purpose |
| --- | --- |
| [Directory](directory.md) | <ul><li>Public registry of practices</li><li>Name and address search for the patient app</li><li>Stores each practice inbox public key</li></ul> |
| [Inbox server](inbox-server.md) | <ul><li>Mailbox for sealed messages addressed to an inbox</li><li>Stores ciphertext and delivery timestamps</li><li>Notifies a subscriber when a new message arrives</li></ul> |
| [Message relay](message-relay.md) | <ul><li>Forwards sealed group messages between a practice portal and patient devices</li><li>Remembers group membership so offline members can catch up</li><li>Does not decrypt payloads</li></ul> |
| [Medication search](medication-search.md) | <ul><li>Search over the BfArM medicinal-product reference files</li><li>Lookup by product name or PZN barcode</li><li>Read-only catalog for the patient medication list</li></ul> |
| [Portal](portal.md) | <ul><li>Practice backend the dashboard calls</li><li>Patients, requests, office profile, and practice chat</li><li>Registers in the directory, watches its inbox, and joins the message relay</li></ul> |
