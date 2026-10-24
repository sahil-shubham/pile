# Math, line numbers and the HTML subset

Inline math sits on the line: the energy $E = mc^2$ and the angle $\theta \in [0, 2\pi)$ read as text.

A tall fraction raises its line: $\displaystyle \frac{\sum_{i=1}^{n} x_i}{\sqrt{n^2 + 1}}$ and the next line keeps its own height.

Display math, centred under its source:

$$
\int_0^\infty e^{-x^2}\,dx = \frac{\sqrt{\pi}}{2}
$$

A math block:

```math
a \\ b = c
```

Code with line numbers:

```rust
fn main() {
    let water = "H2O";
    println!("{water}");
}
```

Water is H<sub>2</sub>O, area is r<sup>2</sup>, <u>underlined</u> words, and a break<br>inside one line.
