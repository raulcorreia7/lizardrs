# Per-project benchmark results

| Setting | Value |
| --- | --- |
| Hyperfine | 2.0.0 |
| Corpora | 10 projects / 10 languages |
| Threads | 1, 2, 4, 8, 16 |
| Runs / warmup | 3 / 1 |
| Command timeout | 120 s |
| Valid cases | 50 / 50 |
| Failed command samples (rust/python) | 0 / 0 |
| Geometric mean wall speedup | 20.16x |

One row per project. Values aggregate hyperfine summary means over valid thread cases; CPU ratio is mean Python CPU divided by mean lizardrs CPU, and RSS ratio is mean lizardrs RSS divided by mean Python RSS. Per-case hyperfine mean, standard deviation, median, minimum, and maximum remain in [summary.md](summary.md), [summary.csv](summary.csv), and [summary.json](summary.json).

![Geometric mean wall speedup by language](speedup-by-language.svg)

| Language | Project | Threads | Valid | lizardrs wall mean (ms) | Python wall mean (ms) | Geomean speedup | Speedup by thread | CPU ratio | RSS ratio | Failed (R/P) |
| --- | --- | --- | ---: | ---: | ---: | ---: | --- | ---: | ---: | ---: |
| c | c/redis | 1,2,4,8,16 | 5/5 | 18.801 | 782.569 | 42.66x | t=1 39.21x; t=2 42.99x; t=4 45.60x; t=8 43.86x; t=16 41.92x | 11.52x | 0.30x | 0/0 |
| cpp | cpp/fmt | 1,2,4,8,16 | 5/5 | 8.003 | 373.284 | 46.65x | t=1 45.39x; t=2 50.20x; t=4 46.40x; t=8 47.60x; t=16 43.89x | 13.12x | 0.25x | 0/0 |
| go | go/cobra | 1,2,4,8,16 | 5/5 | 4.931 | 139.122 | 28.98x | t=1 17.34x; t=2 27.45x; t=4 32.69x; t=8 37.37x; t=16 35.15x | 7.93x | 0.39x | 0/0 |
| javascript | javascript/express | 1,2,4,8,16 | 5/5 | 17.480 | 267.526 | 17.54x | t=1 11.33x; t=2 15.47x; t=4 17.83x; t=8 21.20x; t=16 25.08x | 3.85x | 0.41x | 0/0 |
| kotlin | kotlin/okhttp | 1,2,4,8,16 | 5/5 | 78.989 | 329.887 | 4.88x | t=1 3.77x; t=2 3.07x; t=4 5.06x; t=8 6.24x; t=16 7.60x | 1.33x | 1.29x | 0/0 |
| python | python/django | 1,2,4,8,16 | 5/5 | 73.325 | 490.503 | 7.42x | t=1 5.73x; t=2 6.34x; t=4 7.26x; t=8 8.26x; t=16 10.37x | 2.51x | 0.80x | 0/0 |
| ruby | ruby/rails | 1,2,4,8,16 | 5/5 | 15.963 | 469.380 | 29.91x | t=1 28.41x; t=2 29.69x; t=4 30.00x; t=8 30.53x; t=16 30.98x | 9.32x | 0.33x | 0/0 |
| rust | rust/ripgrep | 1,2,4,8,16 | 5/5 | 5.830 | 297.997 | 54.16x | t=1 41.68x; t=2 49.67x; t=4 57.04x; t=8 68.15x; t=16 57.92x | 13.23x | 0.21x | 0/0 |
| tsx | tsx/material-ui | 1,2,4,8,16 | 5/5 | 22.865 | 296.937 | 13.53x | t=1 11.59x; t=2 12.27x; t=4 12.94x; t=8 15.12x; t=16 16.31x | 3.62x | 0.49x | 0/0 |
| typescript | typescript/zod | 1,2,4,8,16 | 5/5 | 81.715 | 1041.239 | 13.79x | t=1 11.59x; t=2 12.54x; t=4 13.80x; t=8 16.18x; t=16 15.37x | 2.67x | 1.18x | 0/0 |
