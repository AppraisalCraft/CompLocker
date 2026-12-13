# <img src="docs/assets/complocker.png" alt="" width="48" height="48" align="left"> CompLocker

> A comprehensive and local SQL, API and MCP-first property database

CompLocker helps appraisers, brokers, investors and other real estate
professionals keep property records organized. Compare sales, lease terms,
tax assessments and property details over time, and trace each figure back
to its source.

Save and retrieve records through the REST API, an MCP client or the Rust library.

## Try it with your agent

**Compare source documents**

> Read the lease, the 2025 tax bill and the deed for 418 Oak Street and save the
> rent, lease dates, assessed value, taxes and last sale price in CompLocker.
> Compare them with what's already saved for that address and tell me what
> changed, with the source for each figure.

New records start out unverified. You decide which ones to verify.

**Find nearby sales inside a market area**

> Save the boundary in `downtown.geojson` as “Downtown” in CompLocker.
> Using the saved coordinates for 418 Oak Street, find sales from 2025
> within half a mile of that address and inside Downtown. List the closest
> first, with each address, sale date, price and distance. Tell me how many
> sales were left out because they had no coordinates.

## Installation

Build CompLocker from source with Rust and the tools for your system.

| System | Install the build tools |
| --- | --- |
| Windows | Run the [Rust installer](https://rustup.rs/) and follow the prompts to install the C++ build tools. |
| macOS | In Terminal, run `xcode-select --install`, then [install Rust](https://rustup.rs/). |
| Linux | Install GCC or Clang and your distribution’s build tools (`sudo apt install build-essential` on Ubuntu or Debian), then [install Rust](https://rustup.rs/). |

Download and unzip the source using **Code → Download ZIP**. Open a new
PowerShell or terminal window in the folder containing `Cargo.toml` and run

```sh
cargo install --locked --path crates/complocker-cli
complocker --help
```

[Connect your AI agent and create your first database](docs/getting-started.md).

## Optional agent skill

The [CompLocker skill](skills/complocker/SKILL.md) helps your agent trace sale
prices to source documents, compare lease terms and query your records.
Once CompLocker is installed, run this from the downloaded source folder
with Node.js available.

```sh
npx skills add . --skill complocker
```

The skill includes [SQL examples](skills/complocker/references/sql.md) and
[commands for MCP and the REST API](skills/complocker/references/connections.md).

## Data dictionary

Residential field names and lookup values in CompLocker are derived from the RESO Data Dictionary 2.1, published by the Real Estate Standards Organization (RESO), and converted to snake_case. CompLocker is an independent project. It is not certified by, endorsed by, sponsored by, or affiliated with RESO. "RESO" is a trademark of the Real Estate Standards Organization.
