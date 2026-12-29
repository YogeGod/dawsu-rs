# dawsu-pamuso

Safe Rust wrapper around [pamuso](https://github.com/nisico3/pamuso), Nisico's C library for `.osu` files (layer 2, no dawsu! crates). `read` gives pamuso's values and its own text for each timing line and note. Which lines count is decided by the `pamuso` module of `dawsu-osu-format`.

- Never edit `pamuso/`: it is a byte-for-byte copy, checked against `pamuso.lock` by `tests/lock.rs`. What is missing goes to Nisico.
- All `unsafe` code for pamuso stays in this crate. pamuso reads and writes two temp files that `src/temp_file.rs` deletes. `csrc/` checks at each `fread` that the file still holds the same text, because pamuso reads past the end of its lists otherwise. Any other way to open or read a file stops the build.
- **New version:** write `include/`, `src/` and `LICENSE` out of Git itself (`git cat-file blob <id>`; a checkout on Windows may change line endings). Put `commit <id>` and the output of `git ls-tree -r <commit> include src LICENSE` into `pamuso.lock`. Check that `dawsu_pamuso_free` in `csrc/reading.c` knows every pointer, and that `build.rs` lists every source. Then run the tests of this crate and of `dawsu-osu-format`, once with `DAWSU_CORPUS`.
- **Clang** builds it, because Microsoft's compiler cannot. `build.rs` takes `DAWSU_PAMUSO_CC`, then the folder `LIBCLANG_PATH`, then the PATH (`clang-cl` for MSVC targets, `clang` elsewhere).
