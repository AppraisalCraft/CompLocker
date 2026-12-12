use std::{fs, path::Path};
pub const HEADERS: [&str; 26] = [
    "ListingId",
    "StandardStatus",
    "PropertyType",
    "PropertySubType",
    "UnparsedAddress",
    "City",
    "PostalCode",
    "ParcelNumber",
    "ListPrice",
    "Sold Price",
    "ClosePrice",
    "CloseDate",
    "SpecialListingConditions",
    "LivingArea",
    "SqFt",
    "BedroomsTotal",
    "Baths Full",
    "Lot Acres",
    "DOM",
    "Heating",
    "AssociationFee",
    "AssociationFeeFrequency",
    "LeaseRateFrequency",
    "PropertyCondition",
    "View",
    "Open House Flag",
];
#[rustfmt::skip]
pub fn rows() -> Vec<[&'static str; 26]> {
    vec![
        ["TST-10002", "Sold", "Residential", "", "101 Quillfeather Ln", "Marlowe Springs", "39992", "99-0001-001", "$435,000", "$425,000", "", "06/15/2025", "Standard", "1,850", "", "3", "2", "0.25", "34", "Forced Air;Heat Pump", "", "", "", "", "", "Y"],
        ["TST-10003", "Sold", "Residential", "", "214 Bramblewick Dr", "Marlowe Springs", "39993", "99-0001-002", "", "$210,500.50", "", "03/02/2025", "Real Estate Owned", "", "1,120", "", "", "", "", "Electric", "", "", "", "", "", "N"],
        ["TST-10004", "Sold", "Residential", "", "37 Tansy Hollow Rd", "Marlowe Springs", "39994", "", "", "$289,900", "", "04/21/2025", "Short Sale;Estate Sale - As Is", "2,240", "", "", "", "", "", "", "", "", "", "", "", "N"],
        ["TST-10002", "Sold", "Residential", "", "101 Quillfeather Ln", "Marlowe Springs", "39992", "99-0001-001", "$435,000", "$425,000", "", "06/15/2025", "Standard", "1,850", "", "3", "2", "0.25", "34", "Forced Air;Heat Pump", "", "", "", "", "", "Y"],
        ["TST-10006", "Sold", "Residential", "", "580 Oddfellow Ct", "Marlowe Springs", "39996", "", "", "", "", "05/09/2025", "Standard", "1,310", "", "", "", "", "", "", "", "", "", "", "", "N"],
        ["TST-10007", "Sold", "Residential", "Condominium", "21 Harbor Row #4B", "Marlowe Springs", "39997", "", "", "$178,000", "", "07/01/2025", "", "", "980", "", "", "", "", "", "$310.00", "Monthly", "", "", "", "N"],
        ["TST-10008", "Sold", "Residential", "", "9 Marrow Pike", "Marlowe Springs", "39998", "", "", "$150,000", "", "02/14/2025", "", "1,300", "", "", "", "", "", "", "", "", "", "Fixer", "Lake", "N"],
        ["TST-10009", "Sold", "Residential", "", "66 Gossamer Way", "Marlowe Springs", "39999", "", "", "$512,000", "", "08/11/2025", "", "2,600", "", "", "", "", "", "", "", "", "", "New Construction", "", "N"],
        ["TST-10010", "Sold", "Land", "", "Lot 17 Fennimore Rd", "Marlowe Springs", "39990", "", "", "$95,000", "", "09/03/2025", "", "", "", "", "", "5.5", "", "", "", "", "", "", "", "N"],
        ["TST-10011", "Sold", "Residential", "", "1402 Lanternfly St", "Marlowe Springs", "39991", "", "", "$1,030,000", "", "10/20/2025", "Real Estate Owned", "3,105", "", "", "", "1.10", "", "", "", "", "", "", "", "N"],
        ["TST-10012", "Active", "", "", "73 Plumtree Cir", "Marlowe Springs", "39992", "", "$399,000", "", "", "", "", "", "", "", "", "", "12", "", "", "", "", "", "", "N"],
        ["TST-10013", "Pending", "", "", "305 Ironbark Ln", "Marlowe Springs", "39993", "", "$455,000", "", "", "", "", "", "", "", "", "", "41", "", "", "", "", "", "", "N"],
        ["TST-10014", "Withdrawn", "", "", "18 Sallow Meadow Rd", "Marlowe Springs", "39994", "", "$610,000", "", "", "", "", "", "", "", "", "", "96", "", "", "", "", "", "", "N"],
        ["TST-10015", "Showing Only", "", "", "842 Thistledown Ave", "Marlowe Springs", "39995", "", "$275,000", "", "", "", "", "", "", "", "", "", "", "", "", "", "", "", "", "N"],
        ["TST-10016", "Closed", "Residential Lease", "", "12 Larkspur Ct", "Marlowe Springs", "39996", "", "", "", "$2,150", "01/10/2025", "", "", "", "", "", "", "", "", "", "", "Monthly", "", "", "N"],
        ["TST-10017", "Closed", "Residential Lease", "", "450 Cobbleback Rd", "Marlowe Springs", "39997", "", "", "", "$1,950", "02/01/2025", "", "", "", "", "", "", "", "", "", "", "Monthly", "", "", "N"],
        ["TST-10018", "Closed", "Residential Lease", "", "77 Wrenfield Pl", "Marlowe Springs", "39998", "", "", "", "$1,800", "", "", "", "", "", "", "", "", "", "", "", "", "", "", "N"],
        ["TST-10019", "Sold", "Residential", "", "160 Mossgate Dr", "Marlowe Springs", "39999", "", "", "$199,000", "", "11/05/2025", "Short Sale", "1,150", "", "", "", "", "", "", "", "", "", "", "", "N"],
        ["TST-10020", "Sold", "Residential", "", "29 Pennywhistle Ln", "Marlowe Springs", "39990", "", "", "$342,000", "", "12/01/2025", "", "1,640", "", "", "", "", "", "", "", "", "", "", "", "N"],
        ["TST-10021", "Sold", "Residential", "Condominium", "21 Harbor Row #6A", "Marlowe Springs", "39997", "", "", "$184,500", "", "11/18/2025", "", "", "1,010", "", "", "", "", "", "$900.00", "Quarterly", "", "", "", "N"],
        ["TST-10022", "Sold", "Residential", "", "903 Cinderfall Ct", "Marlowe Springs", "39992", "", "", "$267,250", "", "10/09/2025", "", "1,420", "", "", "", "", "", "", "", "", "", "", "", "N"],
        ["TST-10023", "Active", "", "", "51 Hazelmere Blvd", "Marlowe Springs", "39993", "", "$329,900", "", "", "", "", "", "", "", "", "", "5", "", "", "", "", "", "", "N"],
        ["TST-10024", "Active", "", "", "288 Nettlebed Ln", "Marlowe Springs", "39994", "", "$1,250,000", "", "", "", "", "", "", "", "", "", "63", "", "", "", "", "", "", "N"],
        ["TST-10025", "Pending", "", "", "6 Rookery Hill Rd", "Marlowe Springs", "39995", "", "$519,000", "", "", "", "", "", "", "", "", "", "27", "", "", "", "", "", "", "N"],
        ["TST-10026", "Closed", "Residential Lease", "", "340 Jessamine Ct", "Marlowe Springs", "39996", "", "", "", "$2,400", "03/15/2025", "", "", "", "", "", "", "", "", "", "", "Monthly", "", "", "N"],
    ]
}

pub fn residential_export() -> Vec<u8> {
    let mut csv = String::new();
    for row in std::iter::once(HEADERS).chain(rows()) {
        for (index, cell) in row.iter().enumerate() {
            if index > 0 {
                csv.push(',');
            }
            if cell.contains([',', ';', '"']) {
                csv.push('"');
                csv.push_str(&cell.replace('"', "\"\""));
                csv.push('"');
            } else {
                csv.push_str(cell);
            }
        }
        csv.push('\n');
    }
    csv.into_bytes()
}

pub fn write_residential_export(path: &Path) {
    fs::write(path, residential_export()).unwrap();
}
