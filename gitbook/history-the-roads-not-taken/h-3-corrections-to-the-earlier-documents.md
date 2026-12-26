# H.3 Corrections to the earlier documents

- The worked transposition example gave $\cos\bar\phi \approx 0.8115$ for $\bar\phi = 35.71654°$; the correct value is $0.8119150$ (used in §5).
- The old architecture notes said $\cos\varphi$ varies "by about 0.02 %" across a map and Web Mercator departs "under 0.1 m". Across 4 km of latitude at 36° it varies by 0.045 % (±0.023 % about the mean), and the departure reaches 0.226 m (§8).
- The undergraduate notes described thinning in `trace.rs` as Zhang–Suen. The server thins by priority-ordered simple-point removal (§14.3); Zhang–Suen is the phone's algorithm.
- `gps-signal.js` calls the reported accuracy "68 % radius as reported by the Geolocation API"; that is Android's definition, the W3C specification asks for 95 % (§21.1).
