# Annotated bibliography

**Projections and geodesy**

- Snyder, J. P. (1987). *Map Projections: A Working Manual.* USGS Professional Paper 1395. The reference for every projection formula used here: the equirectangular, the Mercator and its scale factor $\sec\varphi$, the radii of curvature. Readable, with worked numbers.
- National Imagery and Mapping Agency (2000). *Department of Defense World Geodetic System 1984.* TR8350.2, 3rd ed. The defining parameters of WGS84 ($a$, $1/f$) behind the $N/M$ ratios of §8.
- EPSG:3857, *WGS 84 / Pseudo-Mercator.* The spherical Web Mercator used by every web map tile, and why it is "pseudo".

**Geometry and vision**

- Hartley, R. & Zisserman, A. (2004). *Multiple View Geometry in Computer Vision*, 2nd ed. Cambridge. Homographies, the DLT, Hartley normalization and conditioning (§6); the standard text.
- Szeliski, R. (2022). *Computer Vision: Algorithms and Applications*, 2nd ed. Springer (free online). Image formation, filtering, morphology, feature detection; the broad map of the territory of Part III.
- Umeyama, S. (1991). "Least-squares estimation of transformation parameters between two point patterns." *IEEE TPAMI* 13(4). The closed-form similarity from $n$ point pairs (§5).
- Bookstein, F. L. (1989). "Principal warps: thin-plate splines and the decomposition of deformations." *IEEE TPAMI* 11(6). The spline that bends the homography through every pin (§7).
- Lindeberg, T. (1998). "Edge detection and ridge detection with automatic scale selection." *IJCV* 30(2). Scale-normalized derivatives and why the $\sigma^2$ factor finds a line's width (§13).
- Frangi, A. F. et al. (1998). "Multiscale vessel enhancement filtering." *MICCAI*. Hessian eigenvalue ratios as a "line-ness" measure, the ancestor of the anisotropy factor.
- Otsu, N. (1979). "A threshold selection method from gray-level histograms." *IEEE Trans. SMC* 9(1). The between-class-variance threshold of §10.3 and §11.
- Borgefors, G. (1986). "Distance transformations in digital images." *CVGIP* 34(3). Chamfer distances and the 3-4 weights (§14.1).
- Zhang, T. Y. & Suen, C. Y. (1984). "A fast parallel algorithm for thinning digital patterns." *CACM* 27(3). The two-sub-iteration thinning of §14.3.
- Ramer, U. (1972). "An iterative procedure for the polygonal approximation of plane curves." *CGIP* 1(3); Douglas, D. H. & Peucker, T. K. (1973). "Algorithms for the reduction of the number of points required to represent a digitized line or its caricature." *The Canadian Cartographer* 10(2). The same simplification, found twice (§14.5).
- Sharma, G., Wu, W. & Dalal, E. N. (2005). "The CIEDE2000 color-difference formula." *Color Research & Application* 30(1); and IEC 61966-2-1 (sRGB). Lab, $\Delta E$ and the sRGB transfer curve (§10.1); a reminder that $\Delta E_{76}$ is the simplest of several colour differences.

**Graphs and queries**

- Euler, L. (1736). "Solutio problematis ad geometriam situs pertinentis." *Commentarii Academiae Scientiarum Imperialis Petropolitanae* 8, 128–140. The Seven Bridges of Königsberg and the birth of graph theory (§17).
- Kleene, S. C. (1938). "On notation for ordinal numbers." *Journal of Symbolic Logic* 3(4); and Kleene, S. C. (1952), *Introduction to Metamathematics*. Strong three-valued logic ($K_3$) behind SQL and Cypher `NULL` propagation (§20.1).
- Codd, E. F. (1970). "A relational model of data for large shared data banks." *Communications of the ACM* 13(6), 377–387. Declarative set-based querying and physical data independence (§17.2).
- Dijkstra, E. W. (1959). "A note on two problems in connexion with graphs." *Numerische Mathematik* 1. Two pages; still the best introduction to §19.
- Hart, P. E., Nilsson, N. J. & Raphael, B. (1968). "A formal basis for the heuristic determination of minimum cost paths." *IEEE Trans. SSC* 4(2). A\* and admissibility.
- Cormen, T. H., Leiserson, C. E., Rivest, R. L. & Stein, C. (2022). *Introduction to Algorithms*, 4th ed. MIT Press. Proofs for Dijkstra, Kruskal and union–find (§15.3, §19).
- Robinson, I., Webber, J. & Eifrem, E. (2015). *Graph Databases*, 2nd ed. O'Reilly (free online); and the openCypher project, *Cypher Query Language Reference*. Index-free adjacency, trail isomorphism, the property-graph model, and the Cypher of Part IV.

**GNSS**

- Kaplan, E. D. & Hegarty, C. J. (eds.) (2017). *Understanding GPS/GNSS: Principles and Applications*, 3rd ed. Artech House. Error budgets, C/N₀, multipath.
- Misra, P. & Enge, P. (2011). *Global Positioning System: Signals, Measurements, and Performance*, revised 2nd ed. Ganga-Jamuna. Accuracy measures (CEP, 2DRMS) derived carefully.
- W3C, *Geolocation API* (Recommendation), `GeolocationCoordinates.accuracy`: the 95 % confidence wording; and MDN Web Docs, `GeolocationCoordinates.accuracy`.
- Android Developers, `android.location.Location#getAccuracy()` (68 % confidence) and `android.location.GnssStatus` (`usedInFix`, `getCn0DbHz`).
- RFC 7240, *Prefer Header for HTTP* (`respond-async`, §22.4); RFC 7946, *The GeoJSON Format* (`[longitude, latitude]`).
