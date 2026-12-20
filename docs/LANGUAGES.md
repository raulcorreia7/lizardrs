# Languages

`lizardrs` ships 35 built-in language readers in one zero-dependency binary.
File extensions are matched case-insensitively; unknown extensions are skipped.

Use the `-l` / `--languages` flag (repeatable) to restrict a scan to one or more
reader names. Names are matched case-sensitively against the **Accepted `-l`
names** column below. For example, `lizardrs -l python src` scans Python files
only. Config files use lower-case section keys such as `[languages.python]` and
`[languages.rust]`; see [CONFIGURATION.md](CONFIGURATION.md).

| Language | Accepted `-l` names | Extensions | Reader notes |
| --- | --- | --- | --- |
| C / C++ | `cpp`, `c` | `.c`, `.cpp`, `.cc`, `.cxx`, `.h`, `.hh`, `.hpp` | Shared C-like reader; C preprocessing is not expanded |
| Java | `java` | `.java` | |
| C# | `csharp` | `.cs` | |
| Go | `go` | `.go` | |
| Rust | `rust` | `.rs` | |
| Python | `python` | `.py` | |
| JavaScript | `javascript`, `js` | `.js`, `.cjs`, `.mjs` | Includes JSX-aware function handling |
| TypeScript | `typescript`, `ts` | `.ts` | |
| TSX / JSX | `tsx`, `jsx` | `.tsx`, `.jsx` | |
| Swift | `swift` | `.swift` | |
| Kotlin | `kotlin` | `.kt`, `.kts` | |
| Dart | `dart` | `.dart` | |
| PHP | `php` | `.php` | |
| Ruby | `ruby` | `.rb` | |
| Lua | `lua` | `.lua` | |
| Perl | `perl` | `.pl`, `.pm` | |
| Zig | `zig` | `.zig` | |
| Scala | `scala` | `.scala` | |
| Groovy | `groovy` | `.groovy`, `.gvy`, `.gy`, `.gsh`, `.gradle` | `Jenkinsfile` is also recognized as Groovy |
| Solidity | `solidity` | `.sol` | |
| GDScript | `GDScript` | `.gd` | |
| TTCN-3 | `ttcn`, `ttcn3` | `.ttcn`, `.ttcnpp` | |
| Objective-C | `objectivec`, `objective-c`, `objc` | `.m`, `.mm` | |
| Erlang | `erlang` | `.erl`, `.hrl`, `.es`, `.escript` | |
| Fortran | `fortran` | `.f70`, `.f90`, `.f95`, `.f03`, `.f08`, `.f`, `.for`, `.ftn`, `.fpp` | |
| Structured Text | `st` | `.st` | |
| R | `r`, `R` | `.r`, `.R` | |
| PL/SQL | `plsql`, `pl/sql` | `.sql`, `.pks`, `.pkb`, `.pls`, `.plb`, `.pck` | |
| COBOL | `cobol` | `.cbl`, `.cob`, `.cobol` | |
| OCaml | `ocaml` | `.ml` | |
| F# | `fsharp` | `.fs`, `.fsx` | |
| Gherkin | `gherkin` | `.feature` | |
| Twig | `twig` | `.twig` | |
| Vue | `vue`, `vuejs` | `.vue` | |
| Svelte | `svelte` | `.svelte` | |

## Notes

- The 35 readers cover 36 benchmark language categories because C and C++ are
  measured separately in the corpus suite.
- Parsing is intentionally structural: readers identify functions, conditions,
  tokens, parameters, and comments without compiling or importing project
  dependencies. Malformed or macro-heavy input may produce partial metrics, as
  in original `lizard`.
- The `--diff` and `--diff-lines` flags use `git` and still apply the selected
  language readers and exclude rules.
- Custom file extensions can be added with `[[custom_languages]]` entries in a
  TOML config file. See
  [CONFIGURATION.md](CONFIGURATION.md#custom-languages).
- The complete corpus list and pinned revisions live in
  [CORPORA.md](CORPORA.md) and `benches/corpora.lock`.
