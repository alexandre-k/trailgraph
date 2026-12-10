# TrailGraph

GPS-anchored trail/park/ski/subway routing on an embedded [Relate](https://relatedb.ai) graph (`trailgraph.rl`), served by one Rust binary (axum) with a Leaflet satellite UI.

## How TrailGraph runs Relate

**As a single file.** The server opens one embedded Relate database file, `$DATA_DIR/trailgraph.rl`
(`./trailgraph.rl` by default, `/data/trailgraph.rl` in the Docker image and on Fly.io, the app's private
files directory on Android). Every map, path, junction, POI and edge lives in that one file. Back it up,
export it, or open it with the `relate` CLI by copying that file.

- Not a directory: there is no multi-file database folder to manage.
- In memory only in unit tests (`Database::open(":memory:")`), so tests never touch your data.
- The file has a single writer: stop the server before opening it with `relate query`.

## Demo

A transposed park map (338 graph nodes, 23 POIs) over satellite imagery, with a route from Live GPS to a POI:

![TrailGraph desktop: transposed map graph and active route](docs/assets/demo-route.jpg)

The RelateDB Cypher drawer runs `trailgraph.route_from_gps` against the same graph, and Smart Search keywords come from the map's POIs:

![TrailGraph Cypher drawer with route_from_gps results](docs/assets/demo-cypher.jpg)

<p align="center">
  <img src="docs/assets/demo-mobile.jpg" alt="TrailGraph on a phone" width="300" />
</p>

## Quick start

```bash
cargo run
# open http://localhost:3000
```

```bash
curl 'localhost:3000/api/route?scenario=park&lat=35.6605&lon=139.729'
curl 'localhost:3000/api/route?scenario=subway&lat=35.68925&lon=139.7001'
curl localhost:3000/api/billing/credits
curl -X POST localhost:3000/api/billing/topup -H 'content-type: application/json' -d '{"credits":5}'
```
### Testing on a phone (HTTPS)

Phone browsers only allow geolocation and clipboard paste on `https://` pages (or `localhost`),
so serve HTTPS next to HTTP:

```bash
HTTPS_PORT=3443 cargo run
# TLS: self-signed certificate ./tls/selfsigned-cert.pem for 127.0.0.1, 192.168.x.y, localhost
# TrailGraph on https://192.168.x.y:3443 (HTTPS)
```

- On first start a self-signed certificate is written to `$DATA_DIR/tls/` for `localhost`,
  `127.0.0.1`, the host name and the current LAN address. It is reused across restarts and
  regenerated when the LAN address changes. Add names with `TLS_SAN=myhost.lan,10.0.0.5`,
  or use your own certificate (for example from `mkcert`) with `TLS_CERT_PATH` + `TLS_KEY_PATH`.
- Open the printed `https://192.168.x.y:3443` on the phone (same Wi-Fi) and accept the warning
  (Chrome: *Advanced → Proceed*; Safari: *Show Details → visit this website*). To avoid the warning,
  install `tls/selfsigned-cert.pem` on the phone as a trusted CA certificate.
- Fedora/firewalld: open the port once with
  `sudo firewall-cmd --add-port=3443/tcp` (add `--permanent` to keep it after reboot).
- Build without HTTPS support: `cargo build --no-default-features --features server`.

Scan: in the UI click **Transpose a Map** → upload/photo → set Pin 1 & Pin 2 on the map photo (GPS via paste or Live GPS) → **Transpose Map**. (5 free scans.)

## Inspect with Relate (stop the server first: `.rl` has a single writer)
```bash
relate query --database trailgraph.rl   # interactive shell on a TTY (no `relate shell` verb in v1.5.0)
relate query --database trailgraph.rl --read-only --mode jsonl -c "MATCH (n) RETURN n.scn AS scn, labels(n)[0] AS label, count(*) AS c ORDER BY scn"
relate serve --help                   # HTTP / MCP surface over the same file
```

## Cypher for judges
```cypher
-- step-free park route (stairs shortcut is excluded)
```

```bash
curl http://localhost:3000/api/maps
curl "http://localhost:3000/api/route?scenario=scan-1730000000"
```

## Layout
- `src/graph/`: Relate graph layer (`types_and_helpers`, `routing`, `scan_insert`)
- `web/js/`: frontend ES modules (`main.js` entry, `state`, `map-view`, `graph-api`, `calibration-ui`, `map-scanner`, `coord-math`)
- Frontend checks: `npm run check:js` (syntax) · `npm test` (unit) · `npm run test:all` (both)
- See `ARCHITECTURE.md` for the full context map and `STATUS.md` for current progress.

## Multipart scan example
`POST /api/scan-map` accepts JSON (UI) **or** `multipart/form-data`:

```bash
curl -X POST localhost:3000/api/scan-map \
  -F "image=@web/samples/park-map.svg" \
  -F 'anchor1_px=[10,20]' \
  -F 'anchor1_gps=[35.66,139.73]'
```

## License

TrailGraph is released under the [MIT License](LICENSE).
