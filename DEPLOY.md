# Deploy TrailGraph on Fly.io

## Prerequisites
- [flyctl](https://fly.io/docs/hands-on/install-flyctl/) installed and logged in (`fly auth login`)
- OpenRouter (or other) VLM API key

## One-time setup

```bash
cd trailgraph

# Create app (pick a unique name if "trailgraph" is taken — edit fly.toml app = "...")
fly launch --no-deploy --copy-config --name trailgraph

# Persistent volume for RelateDB + credits (region should match primary_region)
fly volumes create trailgraph_data --size 1 --region nrt

# Secrets (never commit these)
fly secrets set \
  VLM_API_KEY="sk-or-v1-..." \
  VLM_ENDPOINT="https://openrouter.ai/api/v1/chat/completions" \
  VLM_MODEL="nvidia/nemotron-nano-12b-v2-vl:free"
```

## Deploy

```bash
fly deploy
fly status
fly open
```

App URL: `https://<app-name>.fly.dev`

## CORS / GitHub Pages / Capacitor

The server allows browser origins from:
- `localhost` / `127.0.0.1` (any port)
- `*.github.io`
- Capacitor (`capacitor://`, `http://localhost`)
- Optional extra origins via env `CORS_ORIGINS` (comma-separated)

Point a static frontend at the API:

```js
window.TG_API = 'https://<app-name>.fly.dev';
```

## Local check of production image

```bash
docker build -t trailgraph .
docker run --rm -p 8080:8080 \
  -e VLM_API_KEY -e VLM_ENDPOINT -e VLM_MODEL \
  -v $(pwd)/data:/data trailgraph
curl -s http://127.0.0.1:8080/health
curl -s http://127.0.0.1:8080/api/billing/credits
```

## Notes
- Machine auto-stops when idle (`min_machines_running = 0`); first request may take a few seconds to wake.
- VLM scans can take 30–120s; Fly proxy is usually fine with that.
- DB lives on the volume at `/data/trailgraph.rl`.
- Health check: `GET /health`
