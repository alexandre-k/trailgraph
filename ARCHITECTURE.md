# ARCHITECTURE (context map)

## (a) Files
- Cargo.toml: relate=1.2.0 (1.5.0 needs rustc 1.99), axum 0.8, tokio, serde, serde_json, reqwest 0.13 (json, no TLS)
- src/main.rs: axum server :3000, static web/, credits (credits.txt, default 5), VLM proxy, deterministic fallback
- src/graph.rs: open(), seed_demo(), commit() (1 txn), route(), pixel_to_gps()/Affine, insert_scanned_graph()
- web/index.html + web/app.js: Leaflet UI (Esri World Imagery + OpenTopoMap 30% overlay)
- web/sample-graph.json: bundled offline data {routes{park,ski,forest,subway}: /api/route snapshots, samples{park,trail}: fractional extraction + yha}
- capacitor.config.json, package.json, scripts/build-apk.mjs, BUILD_APK.md: Capacitor Android wrapper (webDir=web; injects ACCESS_FINE_LOCATION/CAMERA)
- web/samples/park-map.svg, trail-map.svg (800x600; match fallback() fractions)
- design-reference/*/code.html: Stitch mockups (tailwind)
- trailgraph.rl (generated), credits.txt (generated)

## (b) Graph (Relate; ids unique per scn)
- Node props (all labels): id, name, kind, lat, lon, goal:bool, scn
- Labels: Waypoint | Amenity | TransitDoor | UserLocation
- Edges: PATH_TO | LIFT_TO | SKI_RUN | EXIT_TO
- Edge props: dist_m:int (haversine of polyline), difficulty: easy|moderate|hard, step_free:bool, source: osm|survey|vlm-scan|fallback-scan, polyline: JSON string [[lat,lon],..], scn
- scn: park | ski | forest | subway | scan (scan replaced on each scan)
- Start nodes: park-gate, ski-base, for-head, sub-car, scan-you (UserLocation). Goals: goal=true
- Route Cypher = graph::ROUTE_CYPHER; params $scn $lat $lon $step_free(park,subway) $allowed=['easy','moderate']
- Scan landmark kinds: waypoint|amenity|transit_door|exit|elevator|stairs|platform|checkpoint (exit/elevator/transit_door -> label TransitDoor; others Waypoint/Amenity). insert_scanned_graph(.., goal:Option<&str>): goal "elevator"|"exit" = nearest such kind to anchor1_gps; scan-you links to nearest landmark
- Edge create: UNWIND $rows AS e MATCH (a {id:e.from,scn:e.scn}) MATCH (b {id:e.to,scn:e.scn}) CREATE (a)-[:TYPE {...}]->(b)

## (c) HTTP
- GET /api/route?scenario=park|ski|forest|subway|scan&lat&lon&step_free?(1|true overrides default) -> {scenario,nodes[{id,name,kind,lat,lon,goal,scn,label}],edges[{type,from,to,dist_m,difficulty,step_free,source,polyline}],polyline,total_m,snap_m,cypher,cypher_executed}; 404 {error}
- POST /api/scan-map {image_base64,anchor1_gps[lat,lon],anchor1_px?[x,y] (default=VLM you_are_here_px),anchor2_px?,anchor2_gps? (or scale_m_per_px? => north-up synthetic 2nd anchor),goal?("elevator"|"exit"),api_key?,img_w?,img_h?,sample?("park"|"trail")} -> {engine:"llama-server"|"fallback",scenario:"scan",credits_left,landmarks,paths,cypher_diff[str],you_are_here_px:[x,y]|null,anchor1_px,needs_pin2:false}; no pin 2/scale -> 200 {needs_pin2:true,you_are_here_px,anchor1_px,engine,credits_left} (credit refunded, nothing written); 402 no credits; 422 bad extraction or no 現在地 and no anchor1_px (credit refunded). Fallback sample extraction reports you_are_here_px = first landmark
- GET /api/billing/credits -> {credits}
- POST /api/billing/topup {credits?=10} -> {credits,added,stub:true}
- VLM prompt asks for 現在地/"You Are Here" as top-level you_are_here_px:[x,y]|null (parsed leniently, out-of-bounds/malformed -> None, never fails extraction)
- VLM: POST http://127.0.0.1:8080/v1/chat/completions model smolvlm2-500m-instruct (env VLM_MODEL/VLM_ENDPOINT, 60s); VLM JSON {landmarks[{name,type station|toilet|shelter|checkpoint|exit,px}],you_are_here_px}; Rust builds ids + paths deterministically
- `/` and other paths -> web/ files
- Static/offline: web/app.js api() treats network error or non-JSON (static host 404) as offline -> bundled sample-graph.json routes + JS affine (mirror of graph::pixel_to_gps) + sample-only client scan (no VLM). API base override: window.TG_API or localStorage.tg_api

## (d) UI tokens (design-reference)
- #121214 stone-deep (body) | #18181B panel | #202024 elevated | #27272A border | #3F3F46 border-strong
- #F4F4F5 ink | #D4D4D8 ink2 | #A1A1AA muted | #D9531E safety-orange (#F27D52 text) | #3B82F6 cobalt (#60A5FA text) | #10B981 emerald | #EF4444 red
- Fonts IBM Plex Sans / JetBrains Mono; radius 3px
- Ref DOM IDs: mobile-map-pane, btn-map-photo, map-chip-text, btn-mobile-recenter, bottom-sheet, btn-toggle-cypher, cypher-chevron, cypher-body, cypher-code, scans-left, btn-top-up, calib-photo-img, photo-pin1-text, photo-pin2-text, btn-scan-board
- GPS/calib IDs: gps-in, btn-gps-apply, btn-device-gps (btn-live same toggle), btn-free-pick, calib-map (Leaflet satellite), calib-hint, mpp, cam-in, btn-snap, btn-elevator, btn-car-exit. On-site: a1 inputs disabled+synced to pos; Free-Pick enables them; photo tap fills pin1 px then pin2; map tap sets pin2 gps (free: pin1 then alternate)
- App-only IDs: map, scenario-tabs(data-scn), tab-scan, route-title, route-stat, route-list, btn-live, modal, btn-close-modal, sample-park, sample-trail, file-in, a1lat a1lon a2lat a2lon, api-key, scan-msg, scan-diff
- Edge colors: PATH_TO orange, LIFT_TO cobalt, SKI_RUN emerald, EXIT_TO orange-text
