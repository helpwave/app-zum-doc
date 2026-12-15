# Practice dashboard

The practice dashboard is the web app a practice uses to run the day. Source lives in `apps/app-zum-doc-administration`. It is a Next.js app and talks to one practice [portal](portal.md).

## Purpose

Staff see incoming patient work in one place and answer it without opening the patient app.

- The start page shows overdue messages, today's appointments, and how open requests split across types.
- Appointment, prescription, and referral queues list each request and its status.
- A patient list and a chat view cover who is connected and what was said.
- The office page holds the practice profile: name, address, opening hours, services, and specializations.
- Onboarding covers the practice key and marks the office ready.

## How it fits

This is the client that calls the portal. The patient apps do not. A request appears here after the portal has taken a sealed message from the [inbox server](inbox-server.md) or a chat item from the [message relay](message-relay.md). The dashboard reads and updates that practice state through the portal API. Publishing the office still happens from the portal into the [directory](directory.md), so patients can find the practice without ever calling the portal themselves.
