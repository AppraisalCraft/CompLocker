const BANNED: &[&str] = &[
    "amt", "pct", "sqm", "sqft", "ms", "noi", "egi", "pgi", "ti", "cam", "grm", "yr", "mo", "qty",
    "num", "desc", "addr", "apn",
];
const ALLOWED: &[&str] = &[
    "id", "url", "json", "sql", "uuid", "http", "mcp", "pdf", "csv", "mls", "cli", "yn", "xtask",
];

/// Find abbreviated identifier tokens outside SQL comments.
pub fn banned_words(text: &str) -> Vec<String> {
    text.lines()
        .map(|line| line.split_once("--").map_or(line, |(code, _)| code))
        .flat_map(|line| line.split(|character: char| !character.is_alphanumeric()))
        .filter(|word| {
            !word.chars().any(char::is_uppercase)
                && !ALLOWED.contains(word)
                && BANNED.contains(word)
        })
        .map(str::to_owned)
        .collect()
}
