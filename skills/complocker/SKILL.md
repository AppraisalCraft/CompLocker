---
name: complocker
description: Use when setting up CompLocker, importing property documents, matching parcels or suites, researching comparable sales and leases, or querying a CompLocker database through SQLite, MCP, REST or the CLI.
---

# CompLocker

Start with the user's property question. Identify the relevant database, property or
parcel, time period and sources. Reuse an existing connection. An unexpected empty
database can mean the command opened a different file.

| Goal | Read |
| --- | --- |
| Install, connect, call an MCP tool or use the local API | [Connections and commands](references/connections.md) |
| Save facts from leases, statements, deeds, tax bills, reports or exports | [Import and review](references/import.md) |
| Write SQL for sales, tenants, rent, income, taxes or provenance | [SQLite queries](references/sql.md) |

Use the interface the user requests. For ordinary agent work prefer connected MCP
tools. For reporting across many records use read-only SQL. Send changes through
CompLocker so validation, citations, revisions and indexes stay consistent.
Respect disabled tools and the scope of the request. A request to compare or
preview records does not authorize saving them.

## Answer a property question

- Match the address, unit and parcel before combining records. One building can
  have many suites, leases and sales.
- Compare like amounts. Show currency, area basis, period, dates and material
  concessions. Distinguish executed leases from asking rents, transfers from
  market sales and actual income from projections.
- Cite the file and page or row for each material figure. Distinguish reported
  facts from calculations. Identify unverified records and conflicting sources.
  Keep missing values unknown. Never turn a quarter into an exact transaction date.
- For imports, summarize saved, skipped and rejected items separately. Leave
  verification to the owner.
