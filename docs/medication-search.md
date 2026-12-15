# Medication search

Medication search answers lookups against the BfArM medicinal-product reference files. Source lives in `services/medical-product-search`. It imports those files into Postgres and serves a read-only API.

## Purpose

Patients can attach a real product to a medication list or a prescription request without the practice hosting a drug catalog.

- Name search returns a page of matching products.
- PZN search is an exact match for a barcode on a package.
- Each response names the dataset date and the source the files came from.
- Replacing the reference files and starting the service again publishes a newer dataset.

## How it fits

The [App zum Doc app](app-zum-doc-app.md) calls this service directly. Name search fills the medication picker. The camera reads a barcode and calls the PZN lookup. This catalog is separate from practice traffic: it is not the [directory](directory.md), the [inbox server](inbox-server.md), or the [message relay](message-relay.md), and it is not a way to reach a [portal](portal.md).
