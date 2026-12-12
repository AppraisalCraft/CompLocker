# SQLite queries

Open the selected file read-only. Inspect `PRAGMA table_info(sale)` or another
table before adapting these queries. Bind user values as parameters. In a
shared file scope results to the intended `locker_id`. These examples assume
one locker. Use `deleted_at IS NULL` for live records and exclude merged rows
where supported. If the address is blank, inspect the structured fields in
`address`. For sources without a filename, follow `source_record.source_id`
to `source.name` using the returned document ID.

Stored money is integer ten-thousandths of a currency unit. Use integer
comparisons and divide by 10000.0 for display. MCP and REST already report
decimal money. Percentages are percentage points. Keep the date precision
beside the stored date, which is the beginning of its interval.

## What sold and what was the reported cap rate?

One row per closed sale. The address is the preferred address on file, which may differ from the address at sale.
For an actual price comparison, restrict to `s.price_basis = 'actual'` and one currency.

```sql
SELECT s.id, a.unparsed_address, s.close_date, s.close_date_precision,
       s.currency, s.close_price / 10000.0 AS price, s.price_basis,
       s.rights_conveyed, s.interest_percent, s.concessions_amount / 10000.0 AS concessions,
       s.net_operating_income / 10000.0 AS income_at_sale,
       s.capitalization_rate_percent, s.review_status,
       d.id AS source_record_id, d.file_name, s.source_locator
FROM sale AS s
JOIN source_record AS d ON d.id = s.source_record_id
LEFT JOIN address AS a ON a.id = (
  SELECT pa.address_id FROM property_address AS pa
  WHERE pa.property_id = s.property_id AND pa.deleted_at IS NULL
  ORDER BY pa.is_primary DESC, pa.id LIMIT 1
) AND a.deleted_at IS NULL AND a.merged_into_id IS NULL
WHERE s.deleted_at IS NULL AND s.merged_into_id IS NULL AND s.status = 'closed'
ORDER BY s.close_date DESC, s.id;
```

## Which tenants pay the highest annual rent per square foot?

One row per qualifying lease, even when several tenants signed. Other periods
and units, including rent per square meter, are excluded. Compare leases on
the same area basis and check `lease_term` for rent steps and abatements. This compares the
reported rent. Review concessions and stepped rent before comparing effective
cost. Missing tenant or suite information stays blank.

```sql
SELECT l.id, a.unparsed_address, sp.identifier AS suite,
       (SELECT group_concat(p.name, ', ')
        FROM party_role AS r JOIN party AS p ON p.id = r.party_id
        WHERE r.subject_kind = 'lease' AND r.subject_id = l.id
          AND r.role = 'tenant' AND r.deleted_at IS NULL
          AND p.deleted_at IS NULL) AS tenants,
       l.rent / 10000.0 AS annual_usd_per_square_foot,
       l.execution_date, l.commencement_date, l.commencement_date_precision,
       l.leased_area, l.leased_area_unit, l.area_basis,
       l.tenant_improvement_allowance / 10000.0 AS improvement_allowance,
       l.tenant_improvement_allowance_basis,
       l.expense_stop / 10000.0 AS expense_stop_amount,
       l.expense_stop_basis, l.expense_stop_period,
       l.term_months, l.free_rent_months, l.lease_type, l.review_status,
       d.id AS source_record_id, d.file_name, l.source_locator
FROM lease AS l
JOIN source_record AS d ON d.id = l.source_record_id
LEFT JOIN space AS sp ON sp.id = l.space_id AND sp.deleted_at IS NULL
LEFT JOIN address AS a ON a.id = (
  SELECT pa.address_id FROM property_address AS pa
  WHERE pa.property_id = l.property_id AND pa.deleted_at IS NULL
  ORDER BY pa.is_primary DESC, pa.id LIMIT 1
) AND a.deleted_at IS NULL AND a.merged_into_id IS NULL
WHERE l.deleted_at IS NULL AND l.merged_into_id IS NULL
  AND l.rent IS NOT NULL AND l.currency = 'USD'
  AND l.rent_basis = 'per_square_foot' AND l.rent_period = 'year'
ORDER BY l.rent DESC, l.id;
```

## What use was recorded for each property?

Check the dated observations before classifying a lease as commercial. A
suite number or rate per square foot does not establish use. Property labels
help find candidates. For historical comparisons, check the source and date
of the relevant observation against the transaction date.

```sql
SELECT o.property_id, o.as_of_date, o.as_of_precision, o.use_system,
       o.use_class, o.use_type, o.use_subtype, o.review_status,
       d.id AS source_record_id, d.file_name, o.source_locator
FROM observation AS o
JOIN source_record AS d ON d.id = o.source_record_id
WHERE o.deleted_at IS NULL
ORDER BY o.property_id, o.as_of_date DESC;
```

## How has operating income changed?

Compare periods of the same length, basis and currency. Keep annualized
figures separate. Each row represents one statement.

```sql
SELECT o.property_id, o.period_end_date, o.period_months, o.basis,
       o.is_annualized, o.currency, o.net_operating_income / 10000.0 AS net_income,
       o.review_status, d.id AS source_record_id, d.file_name, o.source_locator
FROM operating_statement AS o
JOIN source_record AS d ON d.id = o.source_record_id
WHERE o.deleted_at IS NULL
ORDER BY o.property_id, o.currency, o.basis, o.period_months, o.period_end_date;
```

## What did the assessor report for each tax year?

Query assessments directly to include parcel-only bills. A parcel can be linked
to multiple properties. Joining all those links before summing can double-count tax.

```sql
SELECT t.property_id, p.jurisdiction_code, p.parcel_number, t.tax_year,
       t.taxing_authority, t.roll_type, t.currency,
       t.assessed_total / 10000.0 AS assessed_value,
       t.tax_amount / 10000.0 AS tax, t.review_status, d.id AS source_record_id, d.file_name, t.source_locator
FROM assessment AS t
LEFT JOIN parcel AS p ON p.id = t.parcel_id AND p.deleted_at IS NULL
JOIN source_record AS d ON d.id = t.source_record_id
WHERE t.deleted_at IS NULL
ORDER BY t.property_id, t.parcel_id, t.tax_year DESC;
```

## Which indexed records are unverified?

Use the index to find property-linked evidence. An event date can be a
contract date or execution date. Check the underlying record for the actual
closing or commencement date and its precision. The index stores areas in square
meters. For all unverified evidence, including observations and parcel-only
assessments, use `list_unverified` and check its limit.

```sql
SELECT kind, evidence_id, property_id, event_date, state_status
FROM comparable_index
WHERE review_status = 'unverified'
ORDER BY kind, event_date DESC;
```
