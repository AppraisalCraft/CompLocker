// @generated automatically by Diesel CLI.

diesel::table! {
    actor (id) {
        id -> Text,
        locker_id -> Text,
        revision -> Integer,
        created_at -> BigInt,
        updated_at -> BigInt,
        deleted_at -> Nullable<BigInt>,
        created_by -> Nullable<Text>,
        origin_id -> Nullable<Text>,
        kind -> Text,
        display_name -> Text,
    }
}

diesel::table! {
    address (id) {
        id -> Text,
        locker_id -> Text,
        revision -> Integer,
        created_at -> BigInt,
        updated_at -> BigInt,
        deleted_at -> Nullable<BigInt>,
        created_by -> Nullable<Text>,
        origin_id -> Nullable<Text>,
        merged_into_id -> Nullable<Text>,
        country -> Text,
        unparsed_address -> Nullable<Text>,
        street_number -> Nullable<Text>,
        street_direction_prefix -> Nullable<Text>,
        street_name -> Nullable<Text>,
        street_suffix -> Nullable<Text>,
        street_direction_suffix -> Nullable<Text>,
        unit_type -> Nullable<Text>,
        unit_number -> Nullable<Text>,
        sublocality -> Nullable<Text>,
        city -> Nullable<Text>,
        region -> Nullable<Text>,
        postal_code -> Nullable<Text>,
        administrative_area -> Nullable<Text>,
        administrative_area_code -> Nullable<Text>,
        latitude -> Nullable<Double>,
        longitude -> Nullable<Double>,
        geocode_accuracy -> Nullable<Text>,
        street_key -> Nullable<Text>,
        postal_key -> Nullable<Text>,
        locality_key -> Nullable<Text>,
        match_scheme -> Nullable<Text>,
        attributes -> Text,
    }
}

diesel::table! {
    area (id) {
        id -> Text,
        locker_id -> Text,
        revision -> Integer,
        created_at -> BigInt,
        updated_at -> BigInt,
        deleted_at -> Nullable<BigInt>,
        created_by -> Nullable<Text>,
        origin_id -> Nullable<Text>,
        name -> Text,
        name_normalized -> Text,
        category -> Nullable<Text>,
        description -> Nullable<Text>,
        boundary_geojson -> Text,
        source_record_id -> Nullable<Text>,
    }
}

diesel::table! {
    artifact (id) {
        id -> Text,
        locker_id -> Text,
        revision -> Integer,
        created_at -> BigInt,
        updated_at -> BigInt,
        deleted_at -> Nullable<BigInt>,
        created_by -> Nullable<Text>,
        origin_id -> Nullable<Text>,
        sha256 -> Text,
        media_type -> Text,
        byte_length -> BigInt,
        storage_reference -> Text,
        title -> Nullable<Text>,
    }
}

diesel::table! {
    artifact_link (id) {
        id -> Text,
        locker_id -> Text,
        revision -> Integer,
        created_at -> BigInt,
        updated_at -> BigInt,
        deleted_at -> Nullable<BigInt>,
        created_by -> Nullable<Text>,
        origin_id -> Nullable<Text>,
        subject_kind -> Text,
        subject_id -> Text,
        artifact_id -> Text,
        role -> Text,
        caption -> Nullable<Text>,
        taken_date -> Nullable<Text>,
        sort_order -> Integer,
    }
}

diesel::table! {
    assessment (id) {
        id -> Text,
        locker_id -> Text,
        revision -> Integer,
        created_at -> BigInt,
        updated_at -> BigInt,
        deleted_at -> Nullable<BigInt>,
        created_by -> Nullable<Text>,
        origin_id -> Nullable<Text>,
        property_id -> Nullable<Text>,
        parcel_id -> Nullable<Text>,
        source_record_id -> Text,
        source_locator -> Nullable<Text>,
        tax_year -> Integer,
        taxing_authority -> Nullable<Text>,
        roll_type -> Nullable<Text>,
        period_start_date -> Nullable<Text>,
        period_end_date -> Nullable<Text>,
        currency -> Text,
        assessed_land -> Nullable<BigInt>,
        assessed_improvement -> Nullable<BigInt>,
        assessed_total -> Nullable<BigInt>,
        market_total -> Nullable<BigInt>,
        taxable_amount -> Nullable<BigInt>,
        tax_amount -> Nullable<BigInt>,
        review_status -> Text,
        attributes -> Text,
    }
}

diesel::table! {
    change_log (sequence) {
        sequence -> Nullable<BigInt>,
        change_id -> Text,
        transaction_id -> Text,
        replica_id -> Text,
        replica_sequence -> BigInt,
        locker_id -> Text,
        table_name -> Text,
        row_id -> Text,
        operation -> Text,
        base_revision -> Nullable<Integer>,
        revision -> Integer,
        patch -> Text,
        actor_id -> Text,
        changed_at -> BigInt,
    }
}

diesel::table! {
    citation (id) {
        id -> Text,
        locker_id -> Text,
        revision -> Integer,
        created_at -> BigInt,
        updated_at -> BigInt,
        deleted_at -> Nullable<BigInt>,
        created_by -> Nullable<Text>,
        origin_id -> Nullable<Text>,
        subject_kind -> Text,
        subject_id -> Text,
        field -> Nullable<Text>,
        source_record_id -> Text,
        role -> Text,
        note -> Nullable<Text>,
    }
}

diesel::table! {
    comparable_index (id) {
        id -> Text,
        locker_id -> Text,
        kind -> Text,
        evidence_id -> Text,
        property_id -> Text,
        space_id -> Nullable<Text>,
        event_date -> Nullable<Text>,
        currency -> Nullable<Text>,
        amount -> Nullable<BigInt>,
        amount_basis -> Nullable<Text>,
        amount_period -> Nullable<Text>,
        latitude -> Nullable<Double>,
        longitude -> Nullable<Double>,
        building_area_square_meters -> Nullable<Double>,
        land_area_square_meters -> Nullable<Double>,
        year_built -> Nullable<Integer>,
        bedrooms -> Nullable<Integer>,
        unit_count -> Nullable<Integer>,
        state_status -> Text,
        review_status -> Text,
    }
}

diesel::table! {
    feature (id) {
        id -> Text,
        locker_id -> Text,
        revision -> Integer,
        created_at -> BigInt,
        updated_at -> BigInt,
        deleted_at -> Nullable<BigInt>,
        created_by -> Nullable<Text>,
        origin_id -> Nullable<Text>,
        observation_id -> Text,
        subject_kind -> Text,
        subject_id -> Nullable<Text>,
        category -> Text,
        code -> Text,
        code_system -> Nullable<Text>,
        count -> Nullable<Integer>,
        quantity -> Nullable<Double>,
        unit -> Nullable<Text>,
        year -> Nullable<Integer>,
        detail -> Nullable<Text>,
        sort_order -> Integer,
    }
}

diesel::table! {
    field_definition (id) {
        id -> Text,
        locker_id -> Text,
        revision -> Integer,
        created_at -> BigInt,
        updated_at -> BigInt,
        deleted_at -> Nullable<BigInt>,
        created_by -> Nullable<Text>,
        origin_id -> Nullable<Text>,
        applies_to -> Text,
        key -> Text,
        value_type -> Text,
        unit -> Nullable<Text>,
        options -> Nullable<Text>,
        use_scope -> Nullable<Text>,
        label -> Text,
        description -> Nullable<Text>,
        mappings -> Nullable<Text>,
    }
}

diesel::table! {
    identifier (id) {
        id -> Text,
        locker_id -> Text,
        revision -> Integer,
        created_at -> BigInt,
        updated_at -> BigInt,
        deleted_at -> Nullable<BigInt>,
        created_by -> Nullable<Text>,
        origin_id -> Nullable<Text>,
        subject_kind -> Text,
        subject_id -> Text,
        scheme -> Text,
        namespace -> Text,
        value -> Text,
        value_normalized -> Text,
    }
}

diesel::table! {
    lease (id) {
        id -> Text,
        locker_id -> Text,
        revision -> Integer,
        created_at -> BigInt,
        updated_at -> BigInt,
        deleted_at -> Nullable<BigInt>,
        created_by -> Nullable<Text>,
        origin_id -> Nullable<Text>,
        merged_into_id -> Nullable<Text>,
        property_id -> Text,
        space_id -> Nullable<Text>,
        observation_id -> Nullable<Text>,
        source_record_id -> Text,
        source_locator -> Nullable<Text>,
        transaction_type -> Nullable<Text>,
        lease_type -> Nullable<Text>,
        execution_date -> Nullable<Text>,
        commencement_date -> Nullable<Text>,
        commencement_date_precision -> Text,
        expiration_date -> Nullable<Text>,
        term_months -> Nullable<Integer>,
        leased_area -> Nullable<Double>,
        leased_area_unit -> Nullable<Text>,
        area_basis -> Nullable<Text>,
        currency -> Text,
        rent -> Nullable<BigInt>,
        rent_basis -> Nullable<Text>,
        rent_period -> Nullable<Text>,
        effective_rent -> Nullable<BigInt>,
        free_rent_months -> Nullable<Double>,
        tenant_improvement_allowance -> Nullable<BigInt>,
        tenant_improvement_allowance_basis -> Nullable<Text>,
        taxes_paid_by -> Nullable<Text>,
        insurance_paid_by -> Nullable<Text>,
        common_area_maintenance_paid_by -> Nullable<Text>,
        utilities_paid_by -> Nullable<Text>,
        expense_stop -> Nullable<BigInt>,
        expense_stop_basis -> Nullable<Text>,
        expense_stop_period -> Nullable<Text>,
        base_year -> Nullable<Integer>,
        review_status -> Text,
        remarks -> Nullable<Text>,
        attributes -> Text,
    }
}

diesel::table! {
    lease_term (id) {
        id -> Text,
        locker_id -> Text,
        revision -> Integer,
        created_at -> BigInt,
        updated_at -> BigInt,
        deleted_at -> Nullable<BigInt>,
        created_by -> Nullable<Text>,
        origin_id -> Nullable<Text>,
        lease_id -> Text,
        kind -> Text,
        from_date -> Nullable<Text>,
        from_month -> Nullable<Integer>,
        to_month -> Nullable<Integer>,
        rent -> Nullable<BigInt>,
        escalation_type -> Nullable<Text>,
        escalation_percent -> Nullable<Double>,
        escalation_amount -> Nullable<BigInt>,
        interval_months -> Nullable<Integer>,
        index_name -> Nullable<Text>,
        floor_percent -> Nullable<Double>,
        ceiling_percent -> Nullable<Double>,
        abatement_percent -> Nullable<Double>,
    }
}

diesel::table! {
    listing (id) {
        id -> Text,
        locker_id -> Text,
        revision -> Integer,
        created_at -> BigInt,
        updated_at -> BigInt,
        deleted_at -> Nullable<BigInt>,
        created_by -> Nullable<Text>,
        origin_id -> Nullable<Text>,
        merged_into_id -> Nullable<Text>,
        property_id -> Text,
        space_id -> Nullable<Text>,
        observation_id -> Nullable<Text>,
        source_record_id -> Text,
        source_locator -> Nullable<Text>,
        offering_type -> Text,
        standard_status -> Text,
        mls_status -> Nullable<Text>,
        on_market_date -> Nullable<Text>,
        on_market_date_precision -> Text,
        listing_contract_date -> Nullable<Text>,
        purchase_contract_date -> Nullable<Text>,
        off_market_date -> Nullable<Text>,
        available_date -> Nullable<Text>,
        currency -> Text,
        original_list_price -> Nullable<BigInt>,
        list_price -> Nullable<BigInt>,
        asking_rent -> Nullable<BigInt>,
        asking_rent_maximum -> Nullable<BigInt>,
        rent_basis -> Nullable<Text>,
        rent_period -> Nullable<Text>,
        lease_type_offered -> Nullable<Text>,
        available_area_minimum -> Nullable<Double>,
        available_area_maximum -> Nullable<Double>,
        available_area_unit -> Nullable<Text>,
        days_on_market -> Nullable<Integer>,
        cumulative_days_on_market -> Nullable<Integer>,
        review_status -> Text,
        remarks -> Nullable<Text>,
        attributes -> Text,
    }
}

diesel::table! {
    listing_event (id) {
        id -> Text,
        locker_id -> Text,
        revision -> Integer,
        created_at -> BigInt,
        updated_at -> BigInt,
        deleted_at -> Nullable<BigInt>,
        created_by -> Nullable<Text>,
        origin_id -> Nullable<Text>,
        listing_id -> Text,
        event_date -> Text,
        standard_status -> Nullable<Text>,
        list_price -> Nullable<BigInt>,
        rent -> Nullable<BigInt>,
    }
}

diesel::table! {
    local_metadata (key) {
        key -> Text,
        value -> Text,
    }
}

diesel::table! {
    locker (id) {
        id -> Text,
        kind -> Text,
        name -> Text,
        default_currency -> Nullable<Text>,
        default_area_unit -> Nullable<Text>,
        revision -> Integer,
        created_at -> BigInt,
        updated_at -> BigInt,
        deleted_at -> Nullable<BigInt>,
    }
}

diesel::table! {
    observation (id) {
        id -> Text,
        locker_id -> Text,
        revision -> Integer,
        created_at -> BigInt,
        updated_at -> BigInt,
        deleted_at -> Nullable<BigInt>,
        created_by -> Nullable<Text>,
        origin_id -> Nullable<Text>,
        property_id -> Text,
        as_of_date -> Text,
        as_of_precision -> Text,
        method -> Text,
        source_record_id -> Text,
        source_locator -> Nullable<Text>,
        use_system -> Nullable<Text>,
        use_class -> Nullable<Text>,
        use_type -> Nullable<Text>,
        use_subtype -> Nullable<Text>,
        rights -> Nullable<Text>,
        occupant_type -> Nullable<Text>,
        occupancy_percent -> Nullable<Double>,
        number_of_units_total -> Nullable<Integer>,
        unit_basis -> Nullable<Text>,
        number_of_buildings -> Nullable<Integer>,
        project_name -> Nullable<Text>,
        subdivision_name -> Nullable<Text>,
        common_interest -> Nullable<Text>,
        currency -> Nullable<Text>,
        association_fee -> Nullable<BigInt>,
        association_fee_frequency -> Nullable<Text>,
        review_status -> Text,
        attributes -> Text,
    }
}

diesel::table! {
    operating_statement (id) {
        id -> Text,
        locker_id -> Text,
        revision -> Integer,
        created_at -> BigInt,
        updated_at -> BigInt,
        deleted_at -> Nullable<BigInt>,
        created_by -> Nullable<Text>,
        origin_id -> Nullable<Text>,
        property_id -> Text,
        source_record_id -> Text,
        source_locator -> Nullable<Text>,
        period_start_date -> Nullable<Text>,
        period_end_date -> Text,
        period_months -> Integer,
        is_annualized -> Bool,
        basis -> Text,
        currency -> Text,
        potential_gross_income -> Nullable<BigInt>,
        vacancy_loss -> Nullable<BigInt>,
        vacancy_percent -> Nullable<Double>,
        effective_gross_income -> Nullable<BigInt>,
        operating_expenses -> Nullable<BigInt>,
        net_operating_income -> Nullable<BigInt>,
        reimbursements -> Nullable<BigInt>,
        reserves -> Nullable<BigInt>,
        capital_expenditures -> Nullable<BigInt>,
        reserves_in_operating_expenses -> Nullable<Bool>,
        review_status -> Text,
        attributes -> Text,
    }
}

diesel::table! {
    parcel (id) {
        id -> Text,
        locker_id -> Text,
        revision -> Integer,
        created_at -> BigInt,
        updated_at -> BigInt,
        deleted_at -> Nullable<BigInt>,
        created_by -> Nullable<Text>,
        origin_id -> Nullable<Text>,
        merged_into_id -> Nullable<Text>,
        jurisdiction_code -> Text,
        parcel_number -> Text,
        parcel_number_normalized -> Text,
        unit_designator -> Nullable<Text>,
        legal_description -> Nullable<Text>,
        land_area -> Nullable<Double>,
        land_area_unit -> Nullable<Text>,
        boundary_geojson -> Nullable<Text>,
        retired_date -> Nullable<Text>,
        attributes -> Text,
    }
}

diesel::table! {
    party (id) {
        id -> Text,
        locker_id -> Text,
        revision -> Integer,
        created_at -> BigInt,
        updated_at -> BigInt,
        deleted_at -> Nullable<BigInt>,
        created_by -> Nullable<Text>,
        origin_id -> Nullable<Text>,
        merged_into_id -> Nullable<Text>,
        kind -> Text,
        name -> Text,
        name_normalized -> Text,
    }
}

diesel::table! {
    party_role (id) {
        id -> Text,
        locker_id -> Text,
        revision -> Integer,
        created_at -> BigInt,
        updated_at -> BigInt,
        deleted_at -> Nullable<BigInt>,
        created_by -> Nullable<Text>,
        origin_id -> Nullable<Text>,
        subject_kind -> Text,
        subject_id -> Text,
        party_id -> Text,
        role -> Text,
        interest_percent -> Nullable<Double>,
        sequence -> Integer,
    }
}

diesel::table! {
    property (id) {
        id -> Text,
        locker_id -> Text,
        revision -> Integer,
        created_at -> BigInt,
        updated_at -> BigInt,
        deleted_at -> Nullable<BigInt>,
        created_by -> Nullable<Text>,
        origin_id -> Nullable<Text>,
        merged_into_id -> Nullable<Text>,
        name -> Nullable<Text>,
        name_normalized -> Nullable<Text>,
        use_class -> Nullable<Text>,
        use_type -> Nullable<Text>,
        parent_property_id -> Nullable<Text>,
        latitude -> Nullable<Double>,
        longitude -> Nullable<Double>,
        geocode_accuracy -> Nullable<Text>,
    }
}

diesel::table! {
    property_address (id) {
        id -> Text,
        locker_id -> Text,
        revision -> Integer,
        created_at -> BigInt,
        updated_at -> BigInt,
        deleted_at -> Nullable<BigInt>,
        created_by -> Nullable<Text>,
        origin_id -> Nullable<Text>,
        property_id -> Text,
        address_id -> Text,
        role -> Text,
        is_primary -> Bool,
        valid_from_date -> Nullable<Text>,
        valid_to_date -> Nullable<Text>,
    }
}

diesel::table! {
    property_location_key (key) {
        key -> BigInt,
        property_id -> Text,
        locker_id -> Text,
    }
}

diesel::table! {
    property_parcel (id) {
        id -> Text,
        locker_id -> Text,
        revision -> Integer,
        created_at -> BigInt,
        updated_at -> BigInt,
        deleted_at -> Nullable<BigInt>,
        created_by -> Nullable<Text>,
        origin_id -> Nullable<Text>,
        property_id -> Text,
        parcel_id -> Text,
        is_primary -> Bool,
        valid_from_date -> Nullable<Text>,
        valid_to_date -> Nullable<Text>,
    }
}

diesel::table! {
    rent_observation (id) {
        id -> Text,
        locker_id -> Text,
        revision -> Integer,
        created_at -> BigInt,
        updated_at -> BigInt,
        deleted_at -> Nullable<BigInt>,
        created_by -> Nullable<Text>,
        origin_id -> Nullable<Text>,
        property_id -> Text,
        space_id -> Nullable<Text>,
        source_record_id -> Text,
        source_locator -> Nullable<Text>,
        observed_date -> Text,
        unit_type -> Text,
        bedrooms_total -> Nullable<Integer>,
        bathrooms_full -> Nullable<Integer>,
        bathrooms_three_quarter -> Nullable<Integer>,
        bathrooms_half -> Nullable<Integer>,
        unit_area -> Nullable<Double>,
        unit_area_maximum -> Nullable<Double>,
        unit_area_unit -> Nullable<Text>,
        unit_count -> Nullable<Integer>,
        units_available -> Nullable<Integer>,
        currency -> Text,
        rate -> BigInt,
        rate_maximum -> Nullable<BigInt>,
        rate_basis -> Text,
        rate_period -> Text,
        rate_type -> Text,
        concessions_note -> Nullable<Text>,
        review_status -> Text,
        attributes -> Text,
    }
}

diesel::table! {
    resolved_state (id) {
        id -> Text,
        locker_id -> Text,
        property_id -> Text,
        as_of_date -> Nullable<Text>,
        resolver_version -> Integer,
        state -> Text,
    }
}

diesel::table! {
    sale (id) {
        id -> Text,
        locker_id -> Text,
        revision -> Integer,
        created_at -> BigInt,
        updated_at -> BigInt,
        deleted_at -> Nullable<BigInt>,
        created_by -> Nullable<Text>,
        origin_id -> Nullable<Text>,
        merged_into_id -> Nullable<Text>,
        property_id -> Text,
        observation_id -> Nullable<Text>,
        source_record_id -> Text,
        source_locator -> Nullable<Text>,
        transfer_id -> Nullable<Text>,
        listing_id -> Nullable<Text>,
        portfolio_id -> Nullable<Text>,
        statement_id -> Nullable<Text>,
        status -> Text,
        purchase_contract_date -> Nullable<Text>,
        purchase_contract_date_precision -> Text,
        close_date -> Nullable<Text>,
        close_date_precision -> Text,
        currency -> Text,
        close_price -> Nullable<BigInt>,
        contract_price -> Nullable<BigInt>,
        price_basis -> Text,
        price_disclosure -> Nullable<Text>,
        special_listing_conditions -> Text,
        rights_conveyed -> Nullable<Text>,
        interest_percent -> Nullable<Double>,
        buyer_financing -> Text,
        concessions_amount -> Nullable<BigInt>,
        concessions_comments -> Nullable<Text>,
        capitalization_rate_percent -> Nullable<Double>,
        net_operating_income -> Nullable<BigInt>,
        occupancy_percent -> Nullable<Double>,
        gross_rent -> Nullable<BigInt>,
        gross_rent_period -> Nullable<Text>,
        gross_rent_kind -> Nullable<Text>,
        review_status -> Text,
        remarks -> Nullable<Text>,
        attributes -> Text,
    }
}

diesel::table! {
    sale_component (id) {
        id -> Text,
        locker_id -> Text,
        revision -> Integer,
        created_at -> BigInt,
        updated_at -> BigInt,
        deleted_at -> Nullable<BigInt>,
        created_by -> Nullable<Text>,
        origin_id -> Nullable<Text>,
        sale_id -> Text,
        kind -> Text,
        amount -> BigInt,
        description -> Nullable<Text>,
    }
}

diesel::table! {
    sale_portfolio (id) {
        id -> Text,
        locker_id -> Text,
        revision -> Integer,
        created_at -> BigInt,
        updated_at -> BigInt,
        deleted_at -> Nullable<BigInt>,
        created_by -> Nullable<Text>,
        origin_id -> Nullable<Text>,
        source_record_id -> Text,
        source_locator -> Nullable<Text>,
        name -> Nullable<Text>,
        currency -> Text,
        total_price -> Nullable<BigInt>,
        property_count -> Nullable<Integer>,
    }
}

diesel::table! {
    site_state (id) {
        id -> Text,
        locker_id -> Text,
        revision -> Integer,
        created_at -> BigInt,
        updated_at -> BigInt,
        deleted_at -> Nullable<BigInt>,
        created_by -> Nullable<Text>,
        origin_id -> Nullable<Text>,
        observation_id -> Text,
        lot_size_area -> Nullable<Double>,
        lot_size_area_unit -> Nullable<Text>,
        usable_land_area -> Nullable<Double>,
        usable_land_area_unit -> Nullable<Text>,
        frontage_length -> Nullable<Double>,
        frontage_length_unit -> Nullable<Text>,
        depth -> Nullable<Double>,
        depth_unit -> Nullable<Text>,
        zoning -> Nullable<Text>,
        flood_zone -> Nullable<Text>,
        topography -> Nullable<Text>,
        is_corner -> Nullable<Bool>,
        entitlement_status -> Nullable<Text>,
        buildable_units -> Nullable<Integer>,
        buildable_area -> Nullable<Double>,
        buildable_area_unit -> Nullable<Text>,
        attributes -> Text,
    }
}

diesel::table! {
    source (id) {
        id -> Text,
        locker_id -> Text,
        revision -> Integer,
        created_at -> BigInt,
        updated_at -> BigInt,
        deleted_at -> Nullable<BigInt>,
        created_by -> Nullable<Text>,
        origin_id -> Nullable<Text>,
        kind -> Text,
        name -> Text,
        namespace -> Nullable<Text>,
        redistributable -> Nullable<Bool>,
        license_note -> Nullable<Text>,
    }
}

diesel::table! {
    source_record (id) {
        id -> Text,
        locker_id -> Text,
        revision -> Integer,
        created_at -> BigInt,
        updated_at -> BigInt,
        deleted_at -> Nullable<BigInt>,
        created_by -> Nullable<Text>,
        origin_id -> Nullable<Text>,
        source_id -> Text,
        record_kind -> Text,
        external_id -> Nullable<Text>,
        file_name -> Nullable<Text>,
        media_type -> Nullable<Text>,
        byte_length -> Nullable<BigInt>,
        document_date -> Nullable<Text>,
        document_date_precision -> Text,
        capture_method -> Text,
        retrieved_at -> BigInt,
        source_modified_at -> Nullable<BigInt>,
        url -> Nullable<Text>,
        payload -> Nullable<Text>,
        payload_sha256 -> Nullable<Text>,
        artifact_id -> Nullable<Text>,
        confidence -> Nullable<Double>,
        supersedes_id -> Nullable<Text>,
    }
}

diesel::table! {
    space (id) {
        id -> Text,
        locker_id -> Text,
        revision -> Integer,
        created_at -> BigInt,
        updated_at -> BigInt,
        deleted_at -> Nullable<BigInt>,
        created_by -> Nullable<Text>,
        origin_id -> Nullable<Text>,
        property_id -> Text,
        structure_id -> Nullable<Text>,
        kind -> Text,
        identifier -> Text,
        valid_from_date -> Nullable<Text>,
        valid_to_date -> Nullable<Text>,
    }
}

diesel::table! {
    space_state (id) {
        id -> Text,
        locker_id -> Text,
        revision -> Integer,
        created_at -> BigInt,
        updated_at -> BigInt,
        deleted_at -> Nullable<BigInt>,
        created_by -> Nullable<Text>,
        origin_id -> Nullable<Text>,
        observation_id -> Text,
        space_id -> Text,
        area_standard -> Nullable<Text>,
        entry_level -> Nullable<Integer>,
        stories -> Nullable<Integer>,
        bedrooms_total -> Nullable<Integer>,
        bedrooms_above_grade -> Nullable<Integer>,
        bathrooms_full -> Nullable<Integer>,
        bathrooms_full_above_grade -> Nullable<Integer>,
        bathrooms_three_quarter -> Nullable<Integer>,
        bathrooms_half -> Nullable<Integer>,
        bathrooms_half_above_grade -> Nullable<Integer>,
        rooms_above_grade -> Nullable<Integer>,
        living_area -> Nullable<Double>,
        living_area_unit -> Nullable<Text>,
        living_area_source -> Nullable<Text>,
        above_grade_finished_area -> Nullable<Double>,
        above_grade_finished_area_unit -> Nullable<Text>,
        above_grade_unfinished_area -> Nullable<Double>,
        above_grade_unfinished_area_unit -> Nullable<Text>,
        below_grade_finished_area -> Nullable<Double>,
        below_grade_finished_area_unit -> Nullable<Text>,
        below_grade_unfinished_area -> Nullable<Double>,
        below_grade_unfinished_area_unit -> Nullable<Text>,
        rentable_area -> Nullable<Double>,
        rentable_area_unit -> Nullable<Text>,
        usable_area -> Nullable<Double>,
        usable_area_unit -> Nullable<Text>,
        occupancy -> Nullable<Text>,
        attributes -> Text,
    }
}

diesel::table! {
    statement_line (id) {
        id -> Text,
        locker_id -> Text,
        revision -> Integer,
        created_at -> BigInt,
        updated_at -> BigInt,
        deleted_at -> Nullable<BigInt>,
        created_by -> Nullable<Text>,
        origin_id -> Nullable<Text>,
        statement_id -> Text,
        category -> Text,
        code -> Nullable<Text>,
        label -> Text,
        amount -> BigInt,
        sort_order -> Integer,
    }
}

diesel::table! {
    structure (id) {
        id -> Text,
        locker_id -> Text,
        revision -> Integer,
        created_at -> BigInt,
        updated_at -> BigInt,
        deleted_at -> Nullable<BigInt>,
        created_by -> Nullable<Text>,
        origin_id -> Nullable<Text>,
        property_id -> Text,
        kind -> Text,
        label -> Nullable<Text>,
        ordinal -> Integer,
        valid_from_date -> Nullable<Text>,
        valid_to_date -> Nullable<Text>,
    }
}

diesel::table! {
    structure_state (id) {
        id -> Text,
        locker_id -> Text,
        revision -> Integer,
        created_at -> BigInt,
        updated_at -> BigInt,
        deleted_at -> Nullable<BigInt>,
        created_by -> Nullable<Text>,
        origin_id -> Nullable<Text>,
        observation_id -> Text,
        structure_id -> Text,
        area_standard -> Nullable<Text>,
        living_area -> Nullable<Double>,
        living_area_unit -> Nullable<Text>,
        living_area_source -> Nullable<Text>,
        above_grade_finished_area -> Nullable<Double>,
        above_grade_finished_area_unit -> Nullable<Text>,
        above_grade_finished_area_source -> Nullable<Text>,
        finished_area -> Nullable<Double>,
        finished_area_unit -> Nullable<Text>,
        building_area_total -> Nullable<Double>,
        building_area_total_unit -> Nullable<Text>,
        rentable_area -> Nullable<Double>,
        rentable_area_unit -> Nullable<Text>,
        below_grade_unfinished_area -> Nullable<Double>,
        below_grade_unfinished_area_unit -> Nullable<Text>,
        below_grade_finished_area -> Nullable<Double>,
        below_grade_finished_area_unit -> Nullable<Text>,
        year_built -> Nullable<Integer>,
        year_built_source -> Nullable<Text>,
        year_renovated -> Nullable<Integer>,
        stories_total -> Nullable<Double>,
        number_of_units_total -> Nullable<Integer>,
        bedrooms_total -> Nullable<Integer>,
        bedrooms_above_grade -> Nullable<Integer>,
        bathrooms_full -> Nullable<Integer>,
        bathrooms_full_above_grade -> Nullable<Integer>,
        bathrooms_three_quarter -> Nullable<Integer>,
        bathrooms_half -> Nullable<Integer>,
        bathrooms_half_above_grade -> Nullable<Integer>,
        rooms_above_grade -> Nullable<Integer>,
        architectural_style -> Nullable<Text>,
        attachment -> Nullable<Text>,
        construction_method -> Nullable<Text>,
        construction_status -> Nullable<Text>,
        construction_type -> Nullable<Text>,
        clear_height -> Nullable<Double>,
        clear_height_unit -> Nullable<Text>,
        number_of_dock_doors -> Nullable<Integer>,
        number_of_drive_in_doors -> Nullable<Integer>,
        parking_total -> Nullable<Integer>,
        attributes -> Text,
    }
}

diesel::table! {
    transfer (id) {
        id -> Text,
        locker_id -> Text,
        revision -> Integer,
        created_at -> BigInt,
        updated_at -> BigInt,
        deleted_at -> Nullable<BigInt>,
        created_by -> Nullable<Text>,
        origin_id -> Nullable<Text>,
        merged_into_id -> Nullable<Text>,
        property_id -> Text,
        parcel_id -> Nullable<Text>,
        source_record_id -> Text,
        source_locator -> Nullable<Text>,
        jurisdiction_code -> Nullable<Text>,
        instrument_type -> Text,
        instrument_date -> Nullable<Text>,
        recorded_date -> Nullable<Text>,
        document_number -> Nullable<Text>,
        book -> Nullable<Text>,
        page -> Nullable<Text>,
        currency -> Nullable<Text>,
        consideration -> Nullable<BigInt>,
        transfer_tax -> Nullable<BigInt>,
        price_disclosure -> Nullable<Text>,
        interest_conveyed -> Nullable<Text>,
        interest_percent -> Nullable<Double>,
        review_status -> Text,
        attributes -> Text,
    }
}

diesel::table! {
    verification (id) {
        id -> Text,
        locker_id -> Text,
        revision -> Integer,
        created_at -> BigInt,
        updated_at -> BigInt,
        deleted_at -> Nullable<BigInt>,
        created_by -> Nullable<Text>,
        origin_id -> Nullable<Text>,
        subject_kind -> Text,
        subject_id -> Text,
        field -> Nullable<Text>,
        status -> Text,
        method -> Nullable<Text>,
        verified_with -> Nullable<Text>,
        verified_date -> Nullable<Text>,
        note -> Nullable<Text>,
    }
}

diesel::joinable!(actor -> locker (locker_id));
diesel::joinable!(address -> actor (created_by));
diesel::joinable!(address -> locker (locker_id));
diesel::joinable!(area -> actor (created_by));
diesel::joinable!(area -> locker (locker_id));
diesel::joinable!(area -> source_record (source_record_id));
diesel::joinable!(artifact -> actor (created_by));
diesel::joinable!(artifact -> locker (locker_id));
diesel::joinable!(artifact_link -> actor (created_by));
diesel::joinable!(artifact_link -> artifact (artifact_id));
diesel::joinable!(artifact_link -> locker (locker_id));
diesel::joinable!(assessment -> actor (created_by));
diesel::joinable!(assessment -> locker (locker_id));
diesel::joinable!(assessment -> parcel (parcel_id));
diesel::joinable!(assessment -> property (property_id));
diesel::joinable!(assessment -> source_record (source_record_id));
diesel::joinable!(citation -> actor (created_by));
diesel::joinable!(citation -> locker (locker_id));
diesel::joinable!(citation -> source_record (source_record_id));
diesel::joinable!(feature -> actor (created_by));
diesel::joinable!(feature -> locker (locker_id));
diesel::joinable!(feature -> observation (observation_id));
diesel::joinable!(field_definition -> actor (created_by));
diesel::joinable!(field_definition -> locker (locker_id));
diesel::joinable!(identifier -> actor (created_by));
diesel::joinable!(identifier -> locker (locker_id));
diesel::joinable!(lease -> actor (created_by));
diesel::joinable!(lease -> locker (locker_id));
diesel::joinable!(lease -> property (property_id));
diesel::joinable!(lease -> source_record (source_record_id));
diesel::joinable!(lease_term -> actor (created_by));
diesel::joinable!(lease_term -> lease (lease_id));
diesel::joinable!(lease_term -> locker (locker_id));
diesel::joinable!(listing -> actor (created_by));
diesel::joinable!(listing -> locker (locker_id));
diesel::joinable!(listing -> property (property_id));
diesel::joinable!(listing -> source_record (source_record_id));
diesel::joinable!(listing_event -> actor (created_by));
diesel::joinable!(listing_event -> listing (listing_id));
diesel::joinable!(listing_event -> locker (locker_id));
diesel::joinable!(observation -> actor (created_by));
diesel::joinable!(observation -> locker (locker_id));
diesel::joinable!(observation -> property (property_id));
diesel::joinable!(observation -> source_record (source_record_id));
diesel::joinable!(operating_statement -> actor (created_by));
diesel::joinable!(operating_statement -> locker (locker_id));
diesel::joinable!(operating_statement -> property (property_id));
diesel::joinable!(operating_statement -> source_record (source_record_id));
diesel::joinable!(parcel -> actor (created_by));
diesel::joinable!(parcel -> locker (locker_id));
diesel::joinable!(party -> actor (created_by));
diesel::joinable!(party -> locker (locker_id));
diesel::joinable!(party_role -> actor (created_by));
diesel::joinable!(party_role -> locker (locker_id));
diesel::joinable!(party_role -> party (party_id));
diesel::joinable!(property -> actor (created_by));
diesel::joinable!(property -> locker (locker_id));
diesel::joinable!(property_address -> actor (created_by));
diesel::joinable!(property_address -> address (address_id));
diesel::joinable!(property_address -> locker (locker_id));
diesel::joinable!(property_address -> property (property_id));
diesel::joinable!(property_parcel -> actor (created_by));
diesel::joinable!(property_parcel -> locker (locker_id));
diesel::joinable!(property_parcel -> parcel (parcel_id));
diesel::joinable!(property_parcel -> property (property_id));
diesel::joinable!(rent_observation -> actor (created_by));
diesel::joinable!(rent_observation -> locker (locker_id));
diesel::joinable!(rent_observation -> property (property_id));
diesel::joinable!(rent_observation -> source_record (source_record_id));
diesel::joinable!(sale -> actor (created_by));
diesel::joinable!(sale -> listing (listing_id));
diesel::joinable!(sale -> locker (locker_id));
diesel::joinable!(sale -> operating_statement (statement_id));
diesel::joinable!(sale -> property (property_id));
diesel::joinable!(sale -> sale_portfolio (portfolio_id));
diesel::joinable!(sale -> source_record (source_record_id));
diesel::joinable!(sale -> transfer (transfer_id));
diesel::joinable!(sale_component -> actor (created_by));
diesel::joinable!(sale_component -> locker (locker_id));
diesel::joinable!(sale_component -> sale (sale_id));
diesel::joinable!(sale_portfolio -> actor (created_by));
diesel::joinable!(sale_portfolio -> locker (locker_id));
diesel::joinable!(sale_portfolio -> source_record (source_record_id));
diesel::joinable!(site_state -> actor (created_by));
diesel::joinable!(site_state -> locker (locker_id));
diesel::joinable!(site_state -> observation (observation_id));
diesel::joinable!(source -> actor (created_by));
diesel::joinable!(source -> locker (locker_id));
diesel::joinable!(source_record -> actor (created_by));
diesel::joinable!(source_record -> artifact (artifact_id));
diesel::joinable!(source_record -> locker (locker_id));
diesel::joinable!(source_record -> source (source_id));
diesel::joinable!(space -> actor (created_by));
diesel::joinable!(space -> locker (locker_id));
diesel::joinable!(space -> property (property_id));
diesel::joinable!(space_state -> actor (created_by));
diesel::joinable!(space_state -> locker (locker_id));
diesel::joinable!(space_state -> observation (observation_id));
diesel::joinable!(space_state -> space (space_id));
diesel::joinable!(statement_line -> actor (created_by));
diesel::joinable!(statement_line -> locker (locker_id));
diesel::joinable!(statement_line -> operating_statement (statement_id));
diesel::joinable!(structure -> actor (created_by));
diesel::joinable!(structure -> locker (locker_id));
diesel::joinable!(structure -> property (property_id));
diesel::joinable!(structure_state -> actor (created_by));
diesel::joinable!(structure_state -> locker (locker_id));
diesel::joinable!(structure_state -> observation (observation_id));
diesel::joinable!(structure_state -> structure (structure_id));
diesel::joinable!(transfer -> actor (created_by));
diesel::joinable!(transfer -> locker (locker_id));
diesel::joinable!(transfer -> parcel (parcel_id));
diesel::joinable!(transfer -> property (property_id));
diesel::joinable!(transfer -> source_record (source_record_id));
diesel::joinable!(verification -> actor (created_by));
diesel::joinable!(verification -> locker (locker_id));

diesel::allow_tables_to_appear_in_same_query!(
    actor,
    address,
    area,
    artifact,
    artifact_link,
    assessment,
    change_log,
    citation,
    comparable_index,
    feature,
    field_definition,
    identifier,
    lease,
    lease_term,
    listing,
    listing_event,
    local_metadata,
    locker,
    observation,
    operating_statement,
    parcel,
    party,
    party_role,
    property,
    property_address,
    property_location_key,
    property_parcel,
    rent_observation,
    resolved_state,
    sale,
    sale_component,
    sale_portfolio,
    site_state,
    source,
    source_record,
    space,
    space_state,
    statement_line,
    structure,
    structure_state,
    transfer,
    verification,
);
