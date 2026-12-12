# Use CompLocker with your AI agent

Your agent reads the files you give it. CompLocker stores the facts it records.
Choose an agent that supports local Model Context Protocol (MCP) servers and
can read your documents.

## Create a database

After [installing CompLocker](../README.md#installation), open PowerShell on
Windows or a terminal on macOS or Linux. Both commands below use your home
folder so the database stays separate from the source code.

```sh
complocker --database "$HOME/complocker.sqlite3" init
complocker --database "$HOME/complocker.sqlite3" check
```

The second command should print `OK`. Run `echo "$HOME/complocker.sqlite3"` to
see the full path you’ll need next.

## Connect your agent

In your agent’s settings, add a local MCP server. Choose **stdio** if asked
for a transport. The agent will start CompLocker when it needs it.

| Setting | Value |
| --- | --- |
| Name | `CompLocker` |
| Command | `complocker` |
| Arguments, in order | `--database`, the full path printed above, `mcp` |

Enter each argument separately. If the agent takes a JSON configuration,
replace the example path with your own. On Windows, forward slashes work
in JSON paths such as `C:/Users/Alex/complocker.sqlite3`.

```json
{
  "mcpServers": {
    "CompLocker": {
      "command": "complocker",
      "args": ["--database", "/Users/alex/complocker.sqlite3", "mcp"]
    }
  }
}
```

If the agent can’t find the command, run `(Get-Command complocker).Source`
in PowerShell or `command -v complocker` in Terminal. Paste the result into
the command field and reconnect.

## Check your first comp

The database is local, but the agent may send documents to its provider.

> Read the first closed sale in this file. Show me the address, price, date
> and source row or page. Check for an existing comp before saving anything.

After you check the details, ask the agent to save the sale and show you
the unverified record. You can list those records yourself with

```sh
complocker --database "$HOME/complocker.sqlite3" unverified
```

To verify a sale, replace `SALE_ID` with the record’s id after checking it
against the original document.

```sh
complocker --database "$HOME/complocker.sqlite3" verify sale SALE_ID
```
