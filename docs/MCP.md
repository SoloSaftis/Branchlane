# Local MCP server

## Control this window

1. Open **Help → MCP Server** or **Settings → MCP Server**. Choose **This window · HTTP**.
2. The listener is off by default. Choose a free port and click **Start server**. The default address is `http://127.0.0.1:8742/mcp`.
3. **Copy MCP configuration** copies JSON with a `mcpServers` entry for `branchlane`, the displayed URL, HTTP transport and an Authorization bearer header. Paste it into a trusted desktop client supporting this format. For other formats transfer the URL and header to the corresponding settings. **Copy URL** alone omits the secret.
4. Close the panel. The **MCP on** button takes you back to recent client initialization and tool calls. This stateless Streamable HTTP endpoint accepts JSON POSTs from local desktop clients. It rejects browser Origin headers. Activity is a recent history, not a persistent connection list.
5. Click **Stop server** or quit the app to invalidate the token. Copy a new configuration on each start. Anyone with the token on this computer can use the tools directly on the current workspace. Keep the config out of source control, screenshots and shared clipboard histories.

![MCP settings and example activity](mcp.png)

## Launch a separate session

Choose **Background · stdio** or **New window · stdio** to copy a launch configuration using the installed executable path.

```json
{"mcpServers":{"branchlane":{"command":"branchlane","args":["--mcp"]}}}
```

The server speaks newline-delimited JSON-RPC over standard input and output. No HTTP port or background service is enabled. The client starts a separate workspace. Change the argument to `--mcp-window` to launch a visible window owned by the client. Other running windows remain separate. Close the client connection when finished.

Use a trusted client and enable its approval controls. The server runs as your user and has access to your files. Theme and layout changes affect saved preferences. Review actions before authorizing them. Never share credentials in tool arguments.

Start with `list_commands` for descriptions, `get_state` for the active session and `list_settings` for available preferences. Use `set_setting` with a key and string value. Use `dismiss` to clear an open panel or dialog.

## Reviewing a repository

1. Use `open_repository` with a trusted working tree path. Call `get_state` for references, changed paths, staged status and conflicts. Use `app_command` with `{"command":"Refresh"}` after external changes.
2. Use `history` with optional `reference`, `query` and `limit`. Send the full commit ID from history to `show_commit`. Use `diff` with the exact repository-relative path and optional `staged: true` to inspect the index.
3. Review changes before using `stage`. Pass `path`, optionally a zero-based `hunk` and `unstage`, and `confirm: true`. Use `commit` with a nonempty message and confirmation to record the staged snapshot.
4. For other Git actions, use `app_command` with the exact label from `list_commands`. Branch commands take a local `branch` name. Filtering takes a full `reference`. Conflict choices take a changed `path` and replace manual edits. Stage each resolution before committing.
5. Create repository takes an existing directory path. Clone repository needs an empty destination path and a trusted `url`. Pull is fast-forward only. Fetch, Pull and Push use Git’s configured remotes.

All Git writes and network operations require `confirm: true`. That flag is supplied by the client. It does not trigger an extra desktop prompt. Review the target and destination in your client. Git can run configured hooks and filters. Use trusted repositories only. A failed merge can leave a conflict to resolve. Inspect `get_state` after an error.

Use `history` with a query such as `author:Sol path:*.txt content:frost`. For partial staging pass `hunk` and a comma-separated `lines` string to `stage`. Count body rows from zero after the @@ header, including context rows. Select only + or - rows. For example, `"lines":"1,2"` selects the second and third body rows. Review a fresh diff before staging.

Call `resolve_conflict` with a conflicted path to review the original and its blocks. To save and stage, send the same path and original, `confirm: true` and `resolutions` as a JSON-encoded array of replacement strings in order. Include the desired line endings.

## Testing

Run `cargo test --locked`, `cargo build --release --locked` and `python3 tests/mcp.py target/release/branchlane` from the repository root. Append `--mcp-window` for a desktop test. Tests use temporary projects and configuration files.
