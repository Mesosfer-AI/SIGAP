# Offline hazard updates from a posko

SIGAP-Rute accepts signed road closures and reopenings through a local Wi-Fi feed or a QR code. A Meshtastic radio can relay the same signed message between posts. The receiving post makes the message available on its local Wi-Fi. Residents download the region pack before losing internet access.

## Set up the operator and the PWA

Run from the repository root in PowerShell. Keep the signing key on the operator's machine and retain a backup. The frontend and receiving radios only need the public key.

```powershell
$poskoDir = Join-Path $env:LOCALAPPDATA 'SIGAP-Rute-Posko'
New-Item -ItemType Directory -Force -Path $poskoDir | Out-Null
$poskoKey = Join-Path $poskoDir 'operator.pem'
$poskoFeed = Join-Path $poskoDir 'updates.ndjson'
$env:VITE_POSKO_PUBLIC_KEY = (node scripts/posko_server.mjs keygen $poskoKey).Trim()
# Optional default address for this post. Residents can enter another address in the app.
$env:VITE_POSKO_URL = 'http://192.168.4.1:8780'
Push-Location frontend
bun run build
Pop-Location
```

Use the existing HTTPS deployment to install and preload the PWA. The browser needs a secure context to verify signatures and use the camera. A previously configured operator reuses the original public key when rebuilding. `keygen` refuses to replace an existing private key.

## Publish a road closure or reopening

Use the same road graph that the post's clients downloaded. You can also use the JSON manifest from `GET /bff/v1/regions/{id}/pack` in the commands below. Match the edge endpoints to the affected road segment before signing.

```powershell
$poskoGraph = 'backend/data/packs/merapi.graph.json'
$poskoGraphId = (node scripts/posko_server.mjs graph-id $poskoGraph).Trim()
node scripts/posko_server.mjs find-edge $poskoGraph 'Kaliurang'
$poskoEdgeId = 'REPLACE_WITH_THE_MATCHING_EDGE_ID'
$poskoToken = (node scripts/posko_server.mjs issue $poskoKey $poskoFeed merapi $poskoGraphId $poskoEdgeId close).Trim()
```

Use `open` in place of `close` to release a posko closure. Reopening restores normal routing rules and preserves restrictions from KRB and other hazards. For Semeru use the Semeru graph and the `semeru` region. Keep the operator feed between sessions so sequence numbers remain continuous.

## Deliver a signed update

### Wi-Fi local to a post

Start the read-only feed on the post's trusted local network. Set the bind address to the post's Wi-Fi IP in production.

```powershell
node scripts/posko_server.mjs serve $poskoFeed 8780 192.168.4.1
```

In the installed PWA, connect to the post's Wi-Fi and open **Posko → Sinkron dari Posko**. Enter `http://192.168.4.1:8780` or the post's actual address and allow access to the local network when the browser prompts. For local desktop development the relay can bind to `127.0.0.1`.

### QR code with no network

```powershell
$poskoTokenFile = Join-Path $poskoDir 'closure.txt'
$poskoQr = Join-Path $poskoDir 'closure.svg'
$poskoToken | Set-Content -LiteralPath $poskoTokenFile -Encoding ascii
Push-Location frontend
bun run posko:qr $poskoTokenFile $poskoQr
Pop-Location
```

Show or print the SVG. In **Posko**, residents can scan the code, import its image, or paste the signed text. The QR output command creates a new file. Choose a new output filename for each update.

### LoRa between posts over Meshtastic

On both post computers install the [Meshtastic Python SDK](https://python.meshtastic.org/) and `cryptography`. Connect one Meshtastic radio per post over USB. Configure compatible radio settings for the local region and use the same channel. The commands require the index of the configured channel. Turn off MQTT uplink and downlink on that channel for an RF-only test.

```powershell
python -m pip install meshtastic cryptography
# Sender. VITE_POSKO_PUBLIC_KEY contains the trusted public key.
python scripts/posko_meshtastic.py send --port COM3 --channel 1 --token $poskoToken
# Receiver. Its public key must match the sender's. Use the receiver's local feed path.
python scripts/posko_meshtastic.py listen --port COM4 --channel 1 --feed $poskoFeed
```

On the receiver, set `VITE_POSKO_PUBLIC_KEY` to the same public value before running the listener, or pass it with `--public-key`. Run the LAN feed against the receiver's feed file. Test a closure and a reopening across both physical radios before relying on field coverage.

## Message and verification behavior

- The format is `s1.<payload>.<signature>` with unpadded Base64URL fields. The payload is a JSON array with region, graph identifier, edge ID, sequence, issue time, admission deadline, and a `1` closure or `0` reopening. Timestamps are Unix seconds. The P-256 SHA-256 signature uses the 64-byte IEEE P1363 format and covers the ASCII string `s1.<payload>`.
- The app verifies the trusted signature, region, exact graph topology, edge ID, timestamps, and per-edge sequence before storing an update in IndexedDB. Out-of-order or duplicate messages leave the newest state in place. Tokens are limited to 220 ASCII bytes across all three transports.
- The default admission window is one day. Redistribute a fresh signed confirmation of active closures before it ends so newly arriving devices can apply them. A device that already accepted a closure keeps avoiding the road until it receives a valid reopening. The Posko panel shows the age of the stored data.
- Posko messages are operator updates. SIGAP-Rute continues to show PVMBG data with its own source and uses the saved KRB data during offline routing.
