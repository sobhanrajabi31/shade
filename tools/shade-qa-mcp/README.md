# `shade-qa-mcp` & Offline Stealth Harness

Zero-dependency Python 3 stdio MCP server and offline browser audit harness for S·H·A·D·E.

## CLI Usage

```bash
# Run offline unit tests
python -m unittest discover -s tools/shade-qa-mcp/tests -v

# Check for leftover ephemeral profiles
python tools/shade-qa-mcp/audit.py --zero-trace-only

# Run live headless stealth audit against portable Firefox ESR
python tools/shade-qa-mcp/audit.py --stealth-only --firefox /path/to/firefox

# Run full audit (binary + SOCKS5 + stealth + zero-trace)
python tools/shade-qa-mcp/audit.py --shade /path/to/shade --firefox /path/to/firefox
```

## Manual Offline Stealth Harness

```bash
python tools/stealth-harness/server.py --port 8765 --expected-tz Europe/Berlin --expected-locale de-DE
```

Open the printed `http://127.0.0.1:8765/?token=...` URL inside S·H·A·D·E Ghost Browser to view the dark audit table.

## MCP Client Configuration

```json
{
  "mcpServers": {
    "shade-qa-mcp": {
      "command": "python",
      "args": ["tools/shade-qa-mcp/server.py"]
    }
  }
}
```
