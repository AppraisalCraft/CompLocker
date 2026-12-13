# Connections and commands

## Use one database

An installed skill supplies instructions. CompLocker runs separately. If the
command is missing, see Installation in the CompLocker README.
From the downloaded repository root with Rust and native build tools installed,
run `cargo install --locked --path crates/complocker-cli`.

The CLI defaults to `./complocker.sqlite3`. Use an absolute path for a persistent
database shared across tools. For an existing locker verify the file exists
before opening it. Even `check` or `call` can create a new file at a mistyped
path. For a new locker in the home directory, run in a shell or PowerShell

```sh
complocker --database "$HOME/complocker.sqlite3" init
complocker --database "$HOME/complocker.sqlite3" check
```

For a SQLite desktop client, open that same file directly. No database host,
port or password is needed. For a snapshot, use a SQLite backup operation.
Copying a live database file alone can omit recent changes in the write-ahead log. The HTTP token below applies only to the server.

## MCP

Configure a local stdio server named `CompLocker`. Set the executable to
`complocker` or its absolute path. Supply three separate arguments
`--database`, the absolute database path, and `mcp`. Expand home variables
yourself in JSON. Use forward slashes on Windows, for example
`C:/Users/Alex/complocker.sqlite3`.

Use the client's actual tool prefix. Call `describe_schema` with `{}` for available
tools and contract version, then `describe_fields` with `{"kind":"lease"}`.
Use `get_settings` or `complocker --database "$HOME/complocker.sqlite3" settings show`
to diagnose disabled operations. The CLI's `call` respects shared write and
per-tool switches. Do not change settings or switch interfaces to bypass a restriction.

For “Which leases report at least $30 per square foot per year?”,
call `search_records` with the following arguments. Check the lease documents
for execution and any rent steps before describing the rate as signed or initial.

```json
{"kind":"lease","currency":"USD","amount_basis":"per_square_foot","amount_period":"year","amount_minimum":"30.00","limit":100}
```

Use `get_record` with the returned kind and id for details. Search bounds
are inclusive. The default limit is 25 and the maximum is 100. Narrow or split
a search that reaches its limit, or use SQL for a complete report.

For comparable searches, narrow by `property_id`, `text` or `near` with
`latitude`, `longitude` and `radius_meters`. For example, add
`"building_area_minimum":{"value":10000,"unit":"square_feet"}` to filter
by building size. Use `exact_state_only: true` when a carried or later
observation could misrepresent the building at the transaction date.

- Date bounds (`date_from`, `date_to`) exclude undated records unless
  `include_undated` is true.
- Use `standard_status` only with listings. For asking rents specify both
  `amount_basis` and `amount_period` when filtering by amount.

To save a place under a name, call `save_area` with a GeoJSON Polygon,
MultiPolygon, Feature or FeatureCollection in WGS84 `[longitude, latitude]`
order. This rectangle only shows the shape of the arguments; save the official
boundary of a real place.

```json
{"name":"Downtown study area","category":"market_area","boundary":{"type":"Polygon","coordinates":[[[-84.40,33.74],[-84.37,33.74],[-84.37,33.77],[-84.40,33.77],[-84.40,33.74]]]}}
```

Then call `search_properties` to list the properties in it, or give the same
`area` to `search_records`.

```json
{"area":{"name":"Downtown study area"},"use_class":"office","limit":500}
```

The `search_properties` default limit is 100 and the maximum is 500.

## CLI

Use `call` for a single local tool invocation without starting an HTTP server.
It accepts an argument object on standard input or via `--arguments`.

```sh
complocker --database "$HOME/complocker.sqlite3" call find_property --arguments '{"address":"1200 Peachtree St NE, Atlanta, GA 30309"}'
complocker --database "$HOME/complocker.sqlite3" unverified --limit 100
```

## REST and OpenAPI

Use an existing listener if provided. To start one when requested, set
`COMPLOCKER_TOKEN` privately to a strong random secret in the server environment.
Keep it out of chat, logs and checked-in files. This command serves both
`/mcp` and `/v1` on this machine.

```sh
complocker --database "$HOME/complocker.sqlite3" serve --address 127.0.0.1:7878
```

For HTTP MCP alone, `mcp --http 127.0.0.1:7878` requires an explicit
`--token` argument. Prefer `serve` to keep the token out of server arguments.
Stdio needs no token. In another shell with the same token, these commands
use curl 7.76 or newer to inspect the contract and search for
USD sales strictly over one million. Money supports four decimal places.

```sh
curl -sS --fail-with-body -H "Authorization: Bearer $COMPLOCKER_TOKEN" \
  http://127.0.0.1:7878/v1/openapi.json
curl -sS --fail-with-body -H "Authorization: Bearer $COMPLOCKER_TOKEN" \
  'http://127.0.0.1:7878/v1/describe_fields?kind=sale'
curl -sS --fail-with-body -H "Authorization: Bearer $COMPLOCKER_TOKEN" \
  -H 'Content-Type: application/json' -H 'X-Client-Name: research' \
  -d '{"kind":"sale","currency":"USD","amount_minimum":"1000000.0001"}' \
  http://127.0.0.1:7878/v1/search_records
curl -sS --fail-with-body -H "Authorization: Bearer $COMPLOCKER_TOKEN" \
  -H 'Content-Type: application/json' -H 'X-Client-Name: research' \
  -d '{"name":"Downtown study area","boundary":{"type":"Polygon","coordinates":[[[-84.40,33.74],[-84.37,33.74],[-84.37,33.77],[-84.40,33.77],[-84.40,33.74]]]}}' \
  http://127.0.0.1:7878/v1/save_area
curl -sS --fail-with-body -H "Authorization: Bearer $COMPLOCKER_TOKEN" \
  -H 'Content-Type: application/json' \
  -d '{"area":{"name":"Downtown study area"},"limit":500}' \
  http://127.0.0.1:7878/v1/search_properties
```

Use GET with query parameters for `describe_schema`, `describe_fields`,
`get_settings`, `get_record`, `list_unverified`, `list_areas` and `get_area`.
Other tools accept POST
with the MCP argument object as JSON (8 MiB maximum). Inspect the returned
`problems` array on errors.
For batches, HTTP 200 can include rejected records.

| Status | Check |
| --- | --- |
| 401 | Bearer token |
| 403 | Disabled tool or transport, or a refused Host or Origin. Use the loopback address with its port. |
| 409 | Conflicting locator, revision, duplicate or property match. Read the current record before retrying. |
| 422 | Field path, expected value and hint in the returned problem |
