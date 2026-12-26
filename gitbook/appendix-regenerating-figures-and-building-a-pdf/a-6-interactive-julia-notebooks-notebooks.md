# A.6 Interactive Julia Notebooks (`notebooks/`)

To explore every equation, vision filter, RelateDB Cypher query, and GNSS error circle interactively, the repository ships a self-contained four-notebook [Pluto.jl](https://plutojl.org/) curriculum in `notebooks/` pinned by `notebooks/Project.toml`:

| Notebook | Guide Parts & Chapters | Highlights |
| :-------------------------------------------- | :--------------------------- | :-------------------------------------------------------------------------------------------------------- |
| `notebooks/01_geometry_and_rectification.jl` | Part II (§4–§9) | Complex similarity & lever $M(t)$, 4-rung ladder & 2D Newton on `maps/togakushi_ski.png`, WGS84 $N/M$ & pinch-rotate |
| `notebooks/02_computer_vision_pipeline.jl` | Part III (§10–§16) | CIE $L^*a^*b^*$ ramp, Otsu & Tokyo White-Road Rule on `maps/tokyo.jpg`, 6-scale Hessian + CFAR, EDT, thinning, RDP & Kruskal bridging |
| `notebooks/03_graphs_cypher_and_routing.jl` | Part IV & VI (§17–§20, §24–§26) | Live RelateDB Cypher sandbox on `/tmp/` copy of `demo/trailgraph-20261211-1333.rl`, $b^d$ explosion, `UNWIND` vs. `WHERE IN`, snapping, Kleene `NULL`, OSM coverage & Bayes |
| `notebooks/04_gnss_and_uncertainty.jl` | Part V (§21) | 2D Rayleigh dartboard ($1\sigma$/CEP/68%/95%), cliff-occluded HDOP skyplot & ellipse, $0.5\text{ m/s}$ + $20\text{ s}$ heading hold |

Launch the interactive browser UI from the repository root:

```bash
julia --project=notebooks -e 'using Pkg; Pkg.instantiate()'
julia --project=notebooks -e 'using Pluto; Pluto.run()'
```

Or run the headless end-to-end verification test across all four notebooks:

```bash
GKSwstype=100 julia --project=notebooks notebooks/verify_notebooks.jl
```
