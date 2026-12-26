# Zero-Prerequisites Toolkit: Coordinates, Vectors, Distances, Matrices & Complex Numbers

Before we connect a photo to the planet, let's build every mathematical tool used in Part II from absolute zero. If you already know vectors, matrices, and $a + bi$, skim the boxes and enjoy the illustrations; if you have never met them—or forgot them the afternoon after final exams—you are in the exact right place.

### 1. Coordinates & Why Photos Count Downward

Every flat surface can be turned into a grid by picking a starting corner (**origin** $(0, 0)$) and counting two numbers: $x$ (how far right) and $y$ (how far up or down).

In school geometry, $y$ points **up** (just like North on a compass). In digital images, $y$ points **down**—row 0 is the top of the photo, and row 959 is the bottom. Why? Because 1950s television tubes painted pictures line-by-line from top to bottom with an electron beam, and computer graphics never broke the habit! That one tiny historical quirk is why TrailGraph has to flip $y \to -y$ before matching a photo to a north-up map.

### 2. Vectors (Arrows) & The Dot Product

A **vector** $\mathbf{v} = (v_x, v_y)$ is nothing scarier than a straight **arrow** telling you *"step $v_x$ right and $v_y$ up."*
- **Adding arrows** $\mathbf{u} + \mathbf{v}$ means placing them tip-to-tail: $(u_x + v_x,\; u_y + v_y)$.
- **Scaling an arrow** $k\mathbf{v}$ stretches or shrinks it by $k$: $(k v_x,\; k v_y)$.
- **Subtracting two points** $\mathbf{q} - \mathbf{p}$ gives the arrow pointing *from* $\mathbf{p}$ *to* $\mathbf{q}$.
- **Dot product** $\mathbf{u} \cdot \mathbf{v} = u_x v_x + u_y v_y$ multiplies matching pieces and adds them up. Its superpower? **It measures alignment!**
  $$\mathbf{u} \cdot \mathbf{v} = \|\mathbf{u}\|_2 \,\|\mathbf{v}\|_2 \cos\theta,$$
  where $\theta$ is the angle between the two arrows. If $\mathbf{u} \cdot \mathbf{v} = 0$, the arrows meet at an **exact $90^\circ$ right angle** (remember this in Chapter 18 when we snap a toilet perpendicularly onto a trail!).

### 3. Three Ways to Measure Distance: Manhattan, Euclidean, and Chebyshev

Ask someone *"how far is it from $(0, 0)$ to $(4, 3)$?"* and the honest answer is: **it depends on how you are allowed to walk!** Throughout this guide, TrailGraph uses three distinct distance rulers—and you can tell which ruler is in use from the tiny subscript on the double vertical bars $\|\mathbf{p} - \mathbf{q}\|_p$:

{% hint style="info" %}
**Core Concept: Manhattan ($L_1$), Euclidean ($L_2$), and Chebyshev ($L_\infty$) Distances.**
Let $\Delta x = |p_x - q_x|$ and $\Delta y = |p_y - q_y|$ be the horizontal and vertical gaps between two points $\mathbf{p}$ and $\mathbf{q}$:
1. **Manhattan distance** $\|\mathbf{p} - \mathbf{q}\|_1 = \Delta x + \Delta y$: how far a taxi drives on a rectangular city street grid (no cutting diagonally through buildings!). From $(0, 0)$ to $(4, 3)$ is $4 + 3 = 7$ blocks.
2. **Euclidean distance** $\|\mathbf{p} - \mathbf{q}\|_2 = \sqrt{\Delta x^2 + \Delta y^2}$: ordinary crow-flies straight-line distance via Pythagoras' theorem. From $(0, 0)$ to $(4, 3)$ is $\sqrt{4^2 + 3^2} = \sqrt{25} = 5$.
3. **Chebyshev distance** $\|\mathbf{p} - \mathbf{q}\|_\infty = \max(\Delta x, \Delta y)$: the **chessboard king's move**! Because a chess king can step horizontally, vertically, *or diagonally* in a single turn, getting from $(0, 0)$ to $(4, 3)$ takes 3 diagonal steps to $(3, 3)$ plus 1 sideways step to $(4, 3)$—just $\max(4, 3) = \mathbf{4}$ moves!

**Wait—why the infinity symbol $\infty$ on Chebyshev distance?**
All three belong to one unified family called the **$L_p$ norm**:
$$\|\mathbf{p} - \mathbf{q}\|_p = \bigl(\Delta x^p + \Delta y^p\bigr)^{1/p}.$$
Plug in $p = 1$ and you get $\Delta x + \Delta y$ (Manhattan). Plug in $p = 2$ and you get $\sqrt{\Delta x^2 + \Delta y^2}$ (Euclidean). Now crank $p$ huge—say $p = 100$ on $(4, 3)$: $4^{100}$ is roughly $3 \times 10^{12}$ times bigger than $3^{100}$, so $3^{100}$ is invisible next to $4^{100}$, and taking the $100$-th root gives $(4^{100})^{1/100} = 4$! As $p \to \infty$, the biggest coordinate completely dominates, so $\lim_{p\to\infty}(\Delta x^p + \Delta y^p)^{1/p} = \max(\Delta x, \Delta y)$!

TrailGraph uses **Euclidean distance** for real-world trail lengths and colour gaps ($\Delta E_{76}$), and **Chebyshev distance** ($\|p - q\|_\infty \le 2$, meaning within a $5\times 5$ pixel square!) when clustering 8-connected junction pixels (History §H.1) and looking up grid cells in `SegmentIndex` (§26.1).
{% endhint %}

![Three distance rulers from (0,0) to (4,3): Manhattan taxi (7), Euclidean crow-flies (5), and Chebyshev chess king (4), plus their "unit circles" (all points at distance 1 form a diamond, a circle, and a square!).](../assets/concept_distance_metrics.png)

{% hint style="info" %}
![Pafnuty Chebyshev (1821–1894)](../assets/portraits/chebyshev.png)

**Pafnuty Lvovich Chebyshev (1821–1894)** — *The Master of Worst-Case Errors & Chess-King Distances.*
Born in western Russia, Chebyshev walked with a limp from childhood and spent hours building intricate mechanical toys and linkages—a habit that led him to study how closely a machine's motion can match a straight line. Instead of minimizing *average* error, Chebyshev asked how to shrink the **single worst error** ($\max$), which gave birth to the Chebyshev norm $\|\cdot\|_\infty$ and Chebyshev polynomials. Today, whenever a computer checks whether two pixels sit inside the same $5\times 5$ square ($\|p - q\|_\infty \le 2$), it is playing by Chebyshev's chess-king rule.
{% endhint %}

### 4. Matrices as Arrow-Transforming Machines

A **matrix** is simply a neat box of numbers that acts as a **machine**: feed a vector arrow in on the right, and a transformed arrow pops out on the left! For a $2\times 2$ matrix:
$$
\begin{bmatrix} a & b \\ c & d \end{bmatrix}
\begin{bmatrix} x \\ y \end{bmatrix}
=
\begin{bmatrix} a x + b y \\ c x + d y \end{bmatrix}.
$$
Think of each row as taking a dot product with $(x, y)$: the top row computes the new $x$, and the bottom row computes the new $y$. What happens to the two unit arrows $(1, 0)$ (east) and $(0, 1)$ (north)?
- Feed $(1, 0)$ in $\implies$ out pops the **first column** $(a, c)$!
- Feed $(0, 1)$ in $\implies$ out pops the **second column** $(b, d)$!

That gives you a superpower: **the columns of a matrix literally show you where the grid axes land!** And the **determinant** $\det = ad - bc$ is the signed area of the parallelogram formed by those two landed columns. If $\det = 2$, the matrix doubles areas; if $\det = 0$, the matrix squashes the whole 2D plane flat onto a 1D line (no undo/inverse exists!); if $\det < 0$, the matrix **flips the sheet upside down like a pancake** (which is how `src/rectify.rs` catches folded ski maps!).

### 5. Complex Numbers ($a + bi$) as 2D Map Spinners

Forget any school anxiety about *"the imaginary square root of $-1$."* For a mapmaker, a **complex number** $z = x + i y$ is just a 2D point $(x, y)$ written on one line, with one extra rule: **$i^2 = -1$**.
- **Addition**: $(x_1 + i y_1) + (x_2 + i y_2) = (x_1 + x_2) + i(y_1 + y_2)$ — ordinary arrow addition!
- **Multiplication**: multiply out like high-school algebra and replace $i^2$ with $-1$:
  $$(a + bi)(x + iy) = ax + aiy + bix + bi^2y = (ax - by) + i(ay + bx).$$
  Try multiplying $(3 + 2i)$ by $i$: you get $3i + 2i^2 = -2 + 3i$, which is **$(3, 2)$ rotated exactly $90^\circ$ counter-clockwise!** In general, multiplying by $c = s(\cos\alpha + i\sin\alpha)$ stretches every arrow by $s = |c|$ and spins it by $\alpha = \arg c$—no trigonometry tables or $2\times 2$ matrices needed!
- **Complex conjugate** $\bar z = x - i y$: flips the sign of the imaginary part (mirroring across the horizontal axis). Its neatest trick: $z \cdot \bar z = (x + iy)(x - iy) = x^2 - i^2 y^2 = x^2 + y^2 = |z|^2$, always a plain non-negative real number! That is how computers divide complex numbers:
  $$\frac{u}{v} = \frac{u \cdot \bar v}{v \cdot \bar v} = \frac{u \cdot \bar v}{|v|^2}.$$

{% hint style="warning" %}
**Pattern-Interrupt Challenge #4 — Race a Taxi, a Crow, and a Chess King!**
Two junctions on a park map sit at pixels $\mathbf{p} = (10, 12)$ and $\mathbf{q} = (16, 20)$.
1. Compute all three distances between $\mathbf{p}$ and $\mathbf{q}$: Manhattan $\|\mathbf{p} - \mathbf{q}\|_1$, Euclidean $\|\mathbf{p} - \mathbf{q}\|_2$, and Chebyshev $\|\mathbf{p} - \mathbf{q}\|_\infty$.
2. Bonus complex warm-up: compute $(2 + i) \cdot (3 - 4i)$ by hand, and verify that $|(2+i)(3-4i)| = |2+i|\cdot|3-4i|$.
{% endhint %}

{% hint style="success" %}
**Step-by-Step Solution:**
1. First find the horizontal and vertical gaps:
   $$\Delta x = |16 - 10| = 6, \qquad \Delta y = |20 - 12| = 8.$$
   - **Manhattan ($L_1$)**: $6 + 8 = \mathbf{14}$ px (the taxi).
   - **Euclidean ($L_2$)**: $\sqrt{6^2 + 8^2} = \sqrt{36 + 64} = \sqrt{100} = \mathbf{10}$ px (the crow—a classic $6$-$8$-$10$ right triangle!).
   - **Chebyshev ($L_\infty$)**: $\max(6, 8) = \mathbf{8}$ px (the chess king takes 6 diagonal steps + 2 vertical steps).
   Notice the universal ordering: $\|\cdot\|_\infty \le \|\cdot\|_2 \le \|\cdot\|_1$ ($8 \le 10 \le 14$)!
2. Multiply out $(2 + i)(3 - 4i)$:
   $$2(3) + 2(-4i) + i(3) + i(-4i) = 6 - 8i + 3i - 4(-1) = (6 + 4) + (-8 + 3)i = \mathbf{10 - 5i}.$$
   Check lengths: $|2 + i| = \sqrt{4 + 1} = \sqrt{5}$; $|3 - 4i| = \sqrt{9 + 16} = 5$; their product is $5\sqrt{5}$. Meanwhile $|10 - 5i| = \sqrt{100 + 25} = \sqrt{125} = \mathbf{5\sqrt{5}}$. Exact match!
{% endhint %}
