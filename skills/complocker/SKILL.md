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

## Searching by place

When the user names a place such as a school district or market area:

1. Call `list_areas`. If the area is saved, search with `"area":{"name":...}`.
2. If it is missing, find an official boundary, such as from a county or school
   district GIS portal. Register the download with `register_source_document`.
3. Convert it to GeoJSON in WGS84 when needed, with
   `ogr2ogr -f GeoJSON -t_srs EPSG:4326 out.geojson in.shp` or mapshaper, if
   installed. Keep only the wanted district's features, because every feature
   becomes part of the one area. Simplify it if it exceeds 50,000 positions.
4. Call `save_area` with the `source_record_id` from step 2. Saving a new
   version under an existing name needs that area's `id` and `revision`.

`search_records` finds sales, leases and other records; `search_properties`
finds properties whether or not they have records. Both also accept `near`,
`viewport` and `shape`. `search_records` does not return observations. Reach
them by finding the property with `search_properties`, then reading its
observations by `property_id` ([SQLite queries](references/sql.md)). When
`excluded_without_location` is above zero, tell the user how many results were
left out for missing coordinates.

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
