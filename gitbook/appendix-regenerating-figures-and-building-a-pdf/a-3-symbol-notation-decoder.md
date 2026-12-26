# A.3 Symbol & Notation Decoder

{% hint style="info" %}
**Visual Typographic Marks (bars, hats, waves, and brackets):**
This quick-reference table decodes every decoration (tilde, bar, hat, single/double vertical bars) and calculus/set symbol used in the guide so you never have to guess what a mark means.
{% endhint %}

| Mark | Name | Plain-English Meaning |
| :--------- | :----------- | :-------------------------------------------- |
| $\tilde{\mathbf{x}},\ \tilde{\mathbf{w}}$ | Wave / tilde hat | **Homogeneous coordinates**: tack an extra `1` onto `(x, y)` to make `(x, y, 1)` so sliding and perspective fit in one $3\times 3$ matrix. |
| $\bar\phi,\ \bar z$ | Bar on top | Two meanings by context: (1) **average/mean** (e.g. $\bar\phi$ = midpoint latitude), or (2) **complex conjugate** ($\overline{x + iy} = x - iy$, flipping the $y$ sign). |
| $\hat{\mathbf{u}},\ \hat H$ | Pointy hat | **Unit / normalized**: $\hat{\mathbf{u}}$ is a direction arrow shrunk to length `1`; $\hat H$ is a temporary Hartley-normalized matrix. |
| $\lvert x\rvert,\ \lvert c\rvert$ | Single vertical bars | **Plain size**: magnitude of one number ($|-5| = 5$), or zoom factor of complex number $c = s e^{i\alpha}$. |
| $\lVert \mathbf{v}\rVert_2,\ \lVert \mathbf{q}\rVert_\infty$ | Double vertical bars | **Vector ruler**: $\lVert \mathbf{v}\rVert_2$ is ordinary crow-flies Pythagorean length; $\lVert \mathbf{q}\rVert_\infty = \max(|x|, |y|)$ is chessboard king's-move distance. |
| $\sim$ | Tilde | "Equal up to an overall scale factor" (used in homogeneous coordinates $\tilde{\mathbf{w}} \sim H\tilde{\mathbf{x}}$). |
| $\approx$ | Wavy equals | "Approximately equal to." |
| $\in$ / $\mapsto$ | Set / arrow | "Is a member of" ($\in$) / "gets mapped or sent to" ($\mapsto$). |
| $\sum$ / $\iint$ | Sum / double integral | "Add all discrete items up" ($\sum$) / "add up across an entire 2D surface" ($\iint$). |
| $\partial$ | Curly *d* | **Partial derivative**: nudge just this one variable while freezing all other variables. |

| Symbol | Meaning |
| :------------------- | :--------------------------------------------- |
| $(x, y)$ | image pixel, $x$ right, $y$ down |
| $z = x - iy$ | pixel as a complex number with the $y$ axis flipped up |
| $\varphi, \lambda$ | latitude, longitude (degrees in code, radians in formulas) |
| $\gamma = \cos\bar\varphi$ | longitude compression at the map's mean latitude |
| $w = \gamma\lambda + i\varphi$ | ground position as a complex number (isotropic degrees) |
| $c, b$ | complex scale-rotation and translation of the similarity, $w = cz + b$ |
| $\arg c$ | compass rotation angle of complex factor $c$ |
| $\mathbf{H}$ | $3\times3$ homography (§7) or Hessian (§13), by context |
| $\sigma$ | blur scale (Part III) or per-axis GNSS error (Part V) |
| $\Delta$ | "change in" / difference between two points |
| $L^*, a^*, b^*, C^*, h$ | CIE Lab lightness, green–red, blue–yellow, chroma, hue |
| $\Delta E_{76}$ | Euclidean Lab colour distance |
| $W = L^* - 1.5\,C^*$ | whiteness (§10.4) |
| $R_{\mathrm{rel}}$ | CFAR-normalized ridge strength |
| $t^\star$ | clamped projection parameter on a segment |
| $\delta(u, v)$ | true shortest-path distance |
| $V,\ E,\ d_{\text{avg}}$ | graph vertex count, relationship count, and mean outgoing degree (§17) |
| $()-[:\texttt{REL}*1..d]->()$ | Cypher ASCII-art variable-length relationship pattern up to $d$ hops (§17) |
| `T`, `F`, `U` (`NULL`) | Kleene three-valued truth values in Cypher `WHERE` predicates (§20.1) |
