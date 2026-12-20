# Per-project benchmark results

| Setting | Value |
| --- | --- |
| Hyperfine | 2.0.0 |
| Corpora | 108 projects / 36 languages |
| Threads | 1, 16 |
| Runs / warmup | 1 / 0 |
| Command timeout | 60 s |
| Valid cases | 213 / 216 |
| Failed command samples (rust/python) | 0 / 3 |
| Geometric mean wall speedup | 21.97x |

One row per project. Values aggregate hyperfine summary means over valid thread cases; CPU ratio is mean Python CPU divided by mean lizardrs CPU, and RSS ratio is mean lizardrs RSS divided by mean Python RSS. Per-case hyperfine mean, standard deviation, median, minimum, and maximum remain in [summary.md](summary.md), [summary.csv](summary.csv), and [summary.json](summary.json).

![Geometric mean wall speedup by language](speedup-by-language.svg)

| Language | Project | Threads | Valid | lizardrs wall mean (ms) | Python wall mean (ms) | Geomean speedup | Speedup by thread | CPU ratio | RSS ratio | Failed (R/P) |
| --- | --- | --- | ---: | ---: | ---: | ---: | --- | ---: | ---: | ---: |
| c | c/nginx | 1,16 | 2/2 | 16.300 | 891.520 | 52.71x | t=1 55.66x; t=16 49.92x | 26.73x | 0.27x | 0/0 |
| c | c/redis | 1,16 | 2/2 | 23.102 | 1031.338 | 40.66x | t=1 47.00x; t=16 35.18x | 21.07x | 0.32x | 0/0 |
| c | c/sqlite | 1,16 | 2/2 | 17.236 | 806.366 | 46.83x | t=1 46.76x; t=16 46.90x | 23.13x | 0.28x | 0/0 |
| cobol | cobol/carddemo | 1,16 | 2/2 | 13.299 | 158.160 | 13.92x | t=1 8.43x; t=16 22.98x | 4.59x | 0.50x | 0/0 |
| cobol | cobol/cobol-programming-course | 1,16 | 2/2 | 3.471 | 100.720 | 28.66x | t=1 17.22x; t=16 47.72x | 10.09x | 0.26x | 0/0 |
| cobol | cobol/gnucobol | 1,16 | 2/2 | 1.965 | 91.489 | 43.45x | t=1 26.94x; t=16 70.08x | 26.00x | 0.22x | 0/0 |
| cpp | cpp/fmt | 1,16 | 2/2 | 10.077 | 460.596 | 45.55x | t=1 45.91x; t=16 45.19x | 22.56x | 0.24x | 0/0 |
| cpp | cpp/googletest | 1,16 | 2/2 | 11.755 | 447.410 | 37.44x | t=1 38.69x; t=16 36.23x | 19.63x | 0.32x | 0/0 |
| cpp | cpp/nlohmann-json | 1,16 | 2/2 | 8.260 | 344.240 | 44.06x | t=1 38.91x; t=16 49.88x | 19.66x | 0.24x | 0/0 |
| csharp | csharp/AutoMapper | 1,16 | 2/2 | 4.960 | 145.804 | 34.03x | t=1 20.56x; t=16 56.32x | 11.70x | 0.28x | 0/0 |
| csharp | csharp/Humanizer | 1,16 | 2/2 | 17.457 | 324.155 | 21.49x | t=1 16.57x; t=16 27.86x | 7.79x | 0.50x | 0/0 |
| csharp | csharp/Newtonsoft.Json | 1,16 | 2/2 | 16.651 | 319.417 | 21.74x | t=1 17.26x; t=16 27.38x | 8.51x | 0.52x | 0/0 |
| dart | dart/bloc | 1,16 | 2/2 | 21.287 | 288.690 | 13.77x | t=1 13.16x; t=16 14.42x | 7.98x | 0.37x | 0/0 |
| dart | dart/http | 1,16 | 2/2 | 40.678 | 794.781 | 19.51x | t=1 19.58x; t=16 19.45x | 9.31x | 1.68x | 0/0 |
| dart | dart/shelf | 1,16 | 2/2 | 4.633 | 136.983 | 32.96x | t=1 20.92x; t=16 51.94x | 11.09x | 0.26x | 0/0 |
| erlang | erlang/cowboy | 1,16 | 2/2 | 7.644 | 264.306 | 36.04x | t=1 32.41x; t=16 40.07x | 14.01x | 0.41x | 0/0 |
| erlang | erlang/otp | 1,16 | 2/2 | 51.779 | 1551.407 | 25.66x | t=1 32.23x; t=16 20.43x | 13.67x | 1.11x | 0/0 |
| erlang | erlang/rebar3 | 1,16 | 2/2 | 25.535 | 764.727 | 27.34x | t=1 32.26x; t=16 23.16x | 13.98x | 0.72x | 0/0 |
| fortran | fortran/lapack | 1,16 | 2/2 | 150.218 | 2030.572 | 14.78x | t=1 13.20x; t=16 16.55x | 6.39x | 0.85x | 0/0 |
| fortran | fortran/stdlib | 1,16 | 2/2 | 4.739 | 122.869 | 27.09x | t=1 18.42x; t=16 39.83x | 9.69x | 0.29x | 0/0 |
| fortran | fortran/wrf | 1,16 | 2/2 | 213.323 | 2765.644 | 11.63x | t=1 13.65x; t=16 9.91x | 5.23x | 5.69x | 0/0 |
| fsharp | fsharp/FSharp.Data | 1,16 | 1/2 | 11.804 | 422.942 | 35.83x | t=1 35.83x; t=16 n/a | 35.83x | 0.26x | 0/1 |
| fsharp | fsharp/Fantomas | 1,16 | 1/2 | 68.849 | 1914.504 | 27.81x | t=1 27.81x; t=16 n/a | 27.81x | 0.39x | 0/1 |
| fsharp | fsharp/fsharp | 1,16 | 1/2 | 166.977 | 6461.673 | 38.70x | t=1 38.70x; t=16 n/a | 38.68x | 0.86x | 0/1 |
| gdscript | gdscript/dialogic | 1,16 | 2/2 | 1.962 | 86.728 | 40.67x | t=1 22.55x; t=16 73.36x | 32.00x | 0.23x | 0/0 |
| gdscript | gdscript/lorien | 1,16 | 2/2 | 1.159 | 85.408 | 65.19x | t=1 39.20x; t=16 108.43x | 36.63x | 0.23x | 0/0 |
| gdscript | gdscript/pixelorama | 1,16 | 2/2 | 1.837 | 85.962 | 44.37x | t=1 20.82x; t=16 94.55x | 30.48x | 0.23x | 0/0 |
| gherkin | gherkin/behave | 1,16 | 2/2 | 1.176 | 78.802 | 61.56x | t=1 47.66x; t=16 79.52x | 33.66x | 0.23x | 0/0 |
| gherkin | gherkin/cucumber-js | 1,16 | 2/2 | 1.658 | 83.687 | 47.89x | t=1 26.27x; t=16 87.30x | 23.21x | 0.23x | 0/0 |
| gherkin | gherkin/gherkin | 1,16 | 2/2 | 1.913 | 82.495 | 40.11x | t=1 30.51x; t=16 52.73x | 20.20x | 0.22x | 0/0 |
| go | go/cobra | 1,16 | 2/2 | 5.872 | 134.281 | 24.27x | t=1 15.67x; t=16 37.59x | 8.84x | 0.43x | 0/0 |
| go | go/gin | 1,16 | 2/2 | 8.129 | 171.316 | 22.43x | t=1 17.01x; t=16 29.58x | 7.80x | 0.44x | 0/0 |
| go | go/viper | 1,16 | 2/2 | 3.449 | 108.472 | 31.15x | t=1 20.69x; t=16 46.90x | 14.48x | 0.27x | 0/0 |
| groovy | groovy/grails-core | 1,16 | 2/2 | 18.645 | 199.953 | 13.47x | t=1 8.26x; t=16 21.96x | 4.96x | 0.40x | 0/0 |
| groovy | groovy/groovy | 1,16 | 2/2 | 6.760 | 110.777 | 16.92x | t=1 10.45x; t=16 27.38x | 7.39x | 0.26x | 0/0 |
| groovy | groovy/spock | 1,16 | 2/2 | 34.232 | 323.877 | 11.46x | t=1 7.92x; t=16 16.58x | 4.66x | 0.43x | 0/0 |
| java | java/commons-lang | 1,16 | 2/2 | 21.409 | 402.501 | 21.38x | t=1 16.83x; t=16 27.17x | 8.54x | 0.60x | 0/0 |
| java | java/gson | 1,16 | 2/2 | 6.713 | 162.905 | 28.36x | t=1 18.36x; t=16 43.80x | 9.59x | 0.30x | 0/0 |
| java | java/guava | 1,16 | 2/2 | 48.923 | 864.940 | 18.45x | t=1 17.34x; t=16 19.64x | 8.71x | 0.75x | 0/0 |
| javascript | javascript/axios | 1,16 | 2/2 | 10.557 | 184.047 | 20.69x | t=1 12.56x; t=16 34.07x | 6.95x | 0.35x | 0/0 |
| javascript | javascript/express | 1,16 | 2/2 | 22.917 | 304.766 | 16.25x | t=1 11.46x; t=16 23.03x | 6.12x | 0.46x | 0/0 |
| javascript | javascript/webpack | 1,16 | 2/2 | 476.093 | 5137.833 | 10.67x | t=1 10.88x; t=16 10.47x | 4.93x | 3.20x | 0/0 |
| kotlin | kotlin/kotlinx.coroutines | 1,16 | 2/2 | 71.124 | 310.296 | 6.55x | t=1 3.20x; t=16 13.39x | 2.05x | 0.75x | 0/0 |
| kotlin | kotlin/kotlinx.serialization | 1,16 | 2/2 | 9.077 | 113.059 | 15.22x | t=1 6.22x; t=16 37.22x | 4.59x | 0.33x | 0/0 |
| kotlin | kotlin/okhttp | 1,16 | 2/2 | 95.740 | 362.581 | 4.91x | t=1 3.20x; t=16 7.54x | 1.72x | 1.51x | 0/0 |
| lua | lua/kong | 1,16 | 2/2 | 25.928 | 352.319 | 17.24x | t=1 11.39x; t=16 26.09x | 6.32x | 0.50x | 0/0 |
| lua | lua/lapis | 1,16 | 2/2 | 7.389 | 142.266 | 21.02x | t=1 13.93x; t=16 31.72x | 7.51x | 0.33x | 0/0 |
| lua | lua/lua-language-server | 1,16 | 2/2 | 16.975 | 250.888 | 17.63x | t=1 12.29x; t=16 25.30x | 6.21x | 0.63x | 0/0 |
| objc | objc/AFNetworking | 1,16 | 2/2 | 4.332 | 106.243 | 25.73x | t=1 13.90x; t=16 47.62x | 10.81x | 0.24x | 0/0 |
| objc | objc/CocoaLumberjack | 1,16 | 2/2 | 5.197 | 109.671 | 21.74x | t=1 12.59x; t=16 37.55x | 9.33x | 0.25x | 0/0 |
| objc | objc/SDWebImage | 1,16 | 2/2 | 10.552 | 153.725 | 19.43x | t=1 9.50x; t=16 39.75x | 5.80x | 0.34x | 0/0 |
| ocaml | ocaml/dune | 1,16 | 2/2 | 38.947 | 1065.694 | 26.48x | t=1 27.72x; t=16 25.30x | 13.19x | 0.71x | 0/0 |
| ocaml | ocaml/ocaml | 1,16 | 2/2 | 10.365 | 302.077 | 28.53x | t=1 30.10x; t=16 27.05x | 12.05x | 0.41x | 0/0 |
| ocaml | ocaml/ocamlformat | 1,16 | 2/2 | 9.392 | 273.608 | 29.49x | t=1 28.04x; t=16 31.01x | 11.36x | 0.47x | 0/0 |
| perl | perl/ack3 | 1,16 | 2/2 | 3.698 | 98.781 | 26.02x | t=1 14.45x; t=16 46.84x | 10.32x | 0.24x | 0/0 |
| perl | perl/mojo | 1,16 | 2/2 | 12.974 | 139.323 | 14.01x | t=1 6.71x; t=16 29.23x | 4.36x | 0.38x | 0/0 |
| perl | perl/munin | 1,16 | 2/2 | 9.966 | 119.351 | 15.09x | t=1 6.75x; t=16 33.72x | 4.36x | 0.45x | 0/0 |
| php | php/guzzle | 1,16 | 2/2 | 15.693 | 127.995 | 9.03x | t=1 5.37x; t=16 15.17x | 3.59x | 0.51x | 0/0 |
| php | php/laravel-framework | 1,16 | 2/2 | 102.950 | 567.001 | 7.63x | t=1 4.32x; t=16 13.50x | 2.83x | 0.91x | 0/0 |
| php | php/monolog | 1,16 | 2/2 | 8.361 | 115.677 | 17.81x | t=1 7.13x; t=16 44.50x | 5.26x | 0.29x | 0/0 |
| plsql | plsql/db-sample-schemas | 1,16 | 2/2 | 81.549 | 556.726 | 6.72x | t=1 7.03x; t=16 6.42x | 3.05x | 2.61x | 0/0 |
| plsql | plsql/pljson | 1,16 | 2/2 | 9.875 | 141.793 | 17.47x | t=1 9.52x; t=16 32.09x | 5.04x | 0.35x | 0/0 |
| plsql | plsql/utPLSQL | 1,16 | 2/2 | 8.349 | 129.409 | 18.54x | t=1 9.85x; t=16 34.90x | 5.86x | 0.34x | 0/0 |
| python | python/django | 1,16 | 2/2 | 92.723 | 589.935 | 7.63x | t=1 5.70x; t=16 10.20x | 3.29x | 0.98x | 0/0 |
| python | python/flask | 1,16 | 2/2 | 5.035 | 113.276 | 25.81x | t=1 12.16x; t=16 54.79x | 7.72x | 0.28x | 0/0 |
| python | python/requests | 1,16 | 2/2 | 4.718 | 107.660 | 25.50x | t=1 12.02x; t=16 54.09x | 8.44x | 0.28x | 0/0 |
| r | r/dplyr | 1,16 | 2/2 | 5.710 | 137.018 | 27.22x | t=1 16.30x; t=16 45.44x | 9.11x | 0.26x | 0/0 |
| r | r/ggplot2 | 1,16 | 2/2 | 12.952 | 221.732 | 20.57x | t=1 13.90x; t=16 30.45x | 7.51x | 0.38x | 0/0 |
| r | r/shiny | 1,16 | 2/2 | 8.429 | 161.239 | 21.67x | t=1 14.27x; t=16 32.93x | 8.05x | 0.34x | 0/0 |
| ruby | ruby/rack | 1,16 | 2/2 | 3.459 | 154.577 | 46.53x | t=1 36.48x; t=16 59.35x | 19.63x | 0.22x | 0/0 |
| ruby | ruby/rails | 1,16 | 2/2 | 19.964 | 556.525 | 29.12x | t=1 27.15x; t=16 31.22x | 13.97x | 0.31x | 0/0 |
| ruby | ruby/sidekiq | 1,16 | 2/2 | 4.119 | 165.895 | 43.72x | t=1 31.84x; t=16 60.04x | 16.88x | 0.21x | 0/0 |
| rust | rust/ripgrep | 1,16 | 2/2 | 8.011 | 337.115 | 42.64x | t=1 41.17x; t=16 44.15x | 20.76x | 0.21x | 0/0 |
| rust | rust/serde | 1,16 | 2/2 | 5.887 | 252.390 | 45.12x | t=1 39.61x; t=16 51.40x | 18.25x | 0.22x | 0/0 |
| rust | rust/tokio | 1,16 | 2/2 | 10.863 | 398.744 | 38.24x | t=1 35.50x; t=16 41.19x | 17.49x | 0.26x | 0/0 |
| scala | scala/cats | 1,16 | 2/2 | 15.046 | 247.902 | 19.30x | t=1 13.81x; t=16 26.95x | 7.01x | 0.47x | 0/0 |
| scala | scala/http4s | 1,16 | 2/2 | 31.357 | 422.126 | 14.63x | t=1 12.48x; t=16 17.15x | 6.68x | 0.66x | 0/0 |
| scala | scala/zio | 1,16 | 2/2 | 18.185 | 280.599 | 16.90x | t=1 13.20x; t=16 21.63x | 6.26x | 0.61x | 0/0 |
| solidity | solidity/openzeppelin-contracts | 1,16 | 2/2 | 21.779 | 221.604 | 12.50x | t=1 7.39x; t=16 21.14x | 4.66x | 0.38x | 0/0 |
| solidity | solidity/solmate | 1,16 | 2/2 | 6.772 | 121.365 | 19.64x | t=1 11.26x; t=16 34.24x | 6.94x | 0.26x | 0/0 |
| solidity | solidity/uniswap-v4-core | 1,16 | 2/2 | 5.137 | 112.082 | 25.97x | t=1 11.68x; t=16 57.73x | 8.36x | 0.24x | 0/0 |
| st | st/beremiz | 1,16 | 2/2 | 3.028 | 93.862 | 29.27x | t=1 20.87x; t=16 41.06x | 22.26x | 0.22x | 0/0 |
| st | st/openplc-v3 | 1,16 | 2/2 | 4.847 | 91.898 | 17.73x | t=1 12.50x; t=16 25.15x | 14.21x | 0.23x | 0/0 |
| st | st/trust-platform | 1,16 | 2/2 | 1.670 | 90.004 | 49.17x | t=1 33.19x; t=16 72.83x | 25.42x | 0.21x | 0/0 |
| svelte | svelte/immich | 1,16 | 2/2 | 36.779 | 477.098 | 15.77x | t=1 11.88x; t=16 20.94x | 6.14x | 0.41x | 0/0 |
| svelte | svelte/open-webui | 1,16 | 2/2 | 192.718 | 2162.661 | 12.61x | t=1 10.86x; t=16 14.64x | 5.45x | 1.10x | 0/0 |
| svelte | svelte/svelte | 1,16 | 2/2 | 85.155 | 1083.524 | 14.41x | t=1 10.83x; t=16 19.19x | 7.74x | 0.52x | 0/0 |
| swift | swift/Alamofire | 1,16 | 2/2 | 17.976 | 152.873 | 10.68x | t=1 5.61x; t=16 20.32x | 3.46x | 0.61x | 0/0 |
| swift | swift/swift-algorithms | 1,16 | 2/2 | 8.945 | 117.673 | 15.93x | t=1 7.33x; t=16 34.61x | 4.64x | 0.38x | 0/0 |
| swift | swift/vapor | 1,16 | 2/2 | 26.013 | 186.345 | 9.91x | t=1 5.11x; t=16 19.24x | 3.11x | 0.46x | 0/0 |
| tsx | tsx/chakra-ui | 1,16 | 2/2 | 18.669 | 232.672 | 15.06x | t=1 10.17x; t=16 22.31x | 5.11x | 0.30x | 0/0 |
| tsx | tsx/material-ui | 1,16 | 2/2 | 27.132 | 353.620 | 14.00x | t=1 11.86x; t=16 16.54x | 5.89x | 0.54x | 0/0 |
| tsx | tsx/radix-primitives | 1,16 | 2/2 | 75.430 | 915.395 | 12.84x | t=1 11.81x; t=16 13.97x | 5.31x | 0.96x | 0/0 |
| ttcn | ttcn/net-test-suites | 1,16 | 2/2 | 2.103 | 100.156 | 46.33x | t=1 28.38x; t=16 75.65x | 21.94x | 0.22x | 0/0 |
| ttcn | ttcn/ntt | 1,16 | 2/2 | 61.419 | 834.763 | 14.36x | t=1 12.30x; t=16 16.76x | 8.42x | 0.61x | 0/0 |
| ttcn | ttcn/osmo-ttcn3-hacks | 1,16 | 2/2 | 62.067 | 974.911 | 15.06x | t=1 16.12x; t=16 14.06x | 7.12x | 1.22x | 0/0 |
| twig | twig/bolt | 1,16 | 2/2 | 1.320 | 82.261 | 56.99x | t=1 36.34x; t=16 89.38x | 26.10x | 0.23x | 0/0 |
| twig | twig/symfony-demo | 1,16 | 2/2 | 1.275 | 83.873 | 61.07x | t=1 32.15x; t=16 115.99x | 23.82x | 0.23x | 0/0 |
| twig | twig/twig | 1,16 | 2/2 | 1.545 | 82.164 | 48.68x | t=1 32.08x; t=16 73.85x | 33.45x | 0.23x | 0/0 |
| typescript | typescript/nest | 1,16 | 2/2 | 224.447 | 2536.929 | 11.33x | t=1 11.30x; t=16 11.36x | 5.23x | 1.23x | 0/0 |
| typescript | typescript/typeorm | 1,16 | 2/2 | 88.841 | 1079.259 | 12.78x | t=1 11.90x; t=16 13.72x | 5.40x | 1.30x | 0/0 |
| typescript | typescript/zod | 1,16 | 2/2 | 113.323 | 1367.235 | 13.02x | t=1 11.70x; t=16 14.49x | 5.31x | 1.36x | 0/0 |
| vue | vue/element-plus | 1,16 | 2/2 | 22.731 | 298.384 | 16.03x | t=1 11.36x; t=16 22.63x | 6.20x | 0.42x | 0/0 |
| vue | vue/nuxt | 1,16 | 2/2 | 3.656 | 102.802 | 27.64x | t=1 19.12x; t=16 39.96x | 16.24x | 0.22x | 0/0 |
| vue | vue/vue-core | 1,16 | 2/2 | 2.559 | 96.517 | 35.94x | t=1 24.78x; t=16 52.13x | 19.42x | 0.22x | 0/0 |
| zig | zig/zap | 1,16 | 2/2 | 9.357 | 229.053 | 24.45x | t=1 22.28x; t=16 26.83x | 10.63x | 0.60x | 0/0 |
| zig | zig/zig | 1,16 | 2/2 | 128.217 | 1687.487 | 11.57x | t=1 13.89x; t=16 9.65x | 5.95x | 2.46x | 0/0 |
| zig | zig/zls | 1,16 | 2/2 | 14.487 | 235.550 | 17.25x | t=1 14.25x; t=16 20.88x | 6.00x | 0.78x | 0/0 |
