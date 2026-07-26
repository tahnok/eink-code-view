# eink-code-view

An application for Kobo and other e-ink devices for reading code.

Clone a repository, pick a branch, and review its diff against another
branch — or step through commits, or just browse and read files at any
commit.

Built for the **Kobo Elipsa 2E**; other Kobo models should work, since the
platform layer comes from [Plato](https://github.com/baskerville/plato), but
only the Elipsa 2E is being tested.

## What it does

- **Clone over HTTPS** and fetch. Repositories come from `repos.toml` (edit it
  over USB) or from the `+` button on the device.
- **Review a branch against a base.** The diff is taken against the two
  branches' merge base, so commits landed on the base after your branch forked
  don't show up as changes — the same view a pull request gives you.
- **Browse commits.** Commit log, then one commit's message and the files it
  touched, then each file's diff.
- **Browse and read files** at any commit, with syntax highlighting.
- **Diffs in unified or side-by-side layout.** Tap the middle of the page to
  switch; swiping up or down does the same.

E-ink has no color, so added and removed lines are marked by a gutter sign
*and* a background shade, and syntax highlighting uses gray levels with bold
and italic rather than hue.

## Screenshots

Captured from the emulator at the Elipsa 2E's resolution (1404×1872, 227 dpi).

| Unified diff | Side-by-side diff |
| --- | --- |
| ![Unified diff](docs/screenshots/diff-unified.png) | ![Side-by-side diff](docs/screenshots/diff-side-by-side.png) |

| File view | Changed files |
| --- | --- |
| ![File view](docs/screenshots/file-view.png) | ![Changed files](docs/screenshots/changed-files.png) |

### Reading gestures

| Gesture | Effect |
| --- | --- |
| Tap left / right third | Previous / next page |
| Swipe left / right | Previous / next page |
| Tap middle (diff view) | Switch unified ↔ side-by-side |
| Pinch / spread | Smaller / larger text |

## Installing on the device

Your Kobo needs [KFMon](https://github.com/NiLuJe/kfmon) or
[NickelMenu](https://github.com/pgaskin/NickelMenu) already installed — the
same prerequisite as KOReader or Plato.

1. Build the package (see below), or take `codeview.zip` from a release.
2. Connect the Kobo over USB and unzip it into `.adds/`, so the app lands in
   `.adds/codeview/`.
3. Register a launcher:
   - **NickelMenu**: copy `dist/nickelmenu` to `.adds/nm/codeview`.
   - **KFMon**: copy `dist/kfmon.ini` to `.adds/kfmon/config/codeview.ini`
     and put a PNG named `codeview.png` in the library root; opening that
     "book" starts the app.
4. Copy `dist/repos-sample.toml` to `.adds/codeview/repos.toml` and list the
   repositories you want, or add them on the device later.
5. Eject, and launch it from your menu of choice.

Turn Wi-Fi on before cloning or fetching — the app can't bring the interface
up itself yet.

### Smoke checklist for a fresh install

- The app starts and shows the repository list.
- Tapping a repository that isn't cloned yet offers to clone it, and the
  clone completes over Wi-Fi.
- Opening it shows the current branch; *Browse files* lists the tree.
- *Review changes against…* lists changed files with `+`/`-` counts.
- Opening a changed file shows the diff, and the middle tap switches layout.
- Backing out repeatedly returns to the repository list, and exiting brings
  Nickel back.

## Building

The desktop emulator needs SDL2, FreeType, and HarfBuzz:

```sh
apt install libsdl2-dev libfreetype6-dev libharfbuzz-dev
cargo run -p emulator
```

Point it at a working directory with `CODEVIEW_ROOT`, and emulate a specific
device with `PRODUCT` (`condor` is the Elipsa 2E):

```sh
PRODUCT=condor CODEVIEW_ROOT=/path/to/workdir cargo run -p emulator
```

That directory holds `repos.toml` and the `repos/` clones; `fonts`, `icons`,
and `keyboard-layouts` need to be reachable from it too.

### For the device

Cross-compiling needs a cross toolchain and a one-time build of FreeType and
HarfBuzz for the target:

```sh
rustup target add arm-unknown-linux-gnueabihf
apt install meson zip

./download-toolchain.sh   # installs the cross toolchain into toolchain/
./thirdparty/download.sh
./thirdparty/build.sh     # builds libfreetype/libharfbuzz into libs/
./package.sh              # builds the binary and writes codeview.zip
```

The distribution's `gcc-arm-linux-gnueabihf` is deliberately not used here.
It links against the host's glibc, and the Kobo's userland is much older, so
the result asks the device's loader for version symbols it doesn't have and
never starts. `download-toolchain.sh` fetches
[koxtoolchain](https://github.com/koreader/koxtoolchain)'s `kobov4` profile
instead — gcc 14.2 against glibc 2.19, old enough for the device and new
enough for Rust's standard library. The scripts above find it by sourcing
`toolchain-env.sh`; do the same to run cargo against the device target by
hand:

```sh
source ./toolchain-env.sh
cargo build --release --target arm-unknown-linux-gnueabihf -p codeview-app
```

Everything else is pure Rust and cross-compiles without extra setup: git
access is [gitoxide](https://github.com/GitoxideLabs/gitoxide), so there is no
libgit2 or OpenSSL to build, and TLS is rustls.

## Testing

```sh
cargo test
```

The git layer's tests build fixture repositories with the real `git` binary
and check the results against its behavior. The emulator can also replay a
scripted session headlessly, which is how the screens are checked:

```sh
SDL_VIDEODRIVER=dummy PRODUCT=condor CODEVIEW_ROOT=$PWD/workdir \
CODEVIEW_SCRIPT="settle|tap:400,155|shot:/tmp/repo.png" \
cargo run -p emulator
```

## Not yet supported

- **SSH remotes.** HTTPS only for now; `git@…` URLs are rejected with a
  message rather than failing obscurely.
- **Private repositories**, which need credentials the app can't collect yet.
- **Bringing Wi-Fi up** from inside the app.
- **Writing anything.** This is a reader: no commits, comments, or reviews are
  sent anywhere.

## Layout

```
crates/core/      Plato's UI and platform layer, vendored and stripped
crates/codeview/  the app: git access, screens, navigation
crates/app/       the Kobo binary
crates/emulator/  the desktop binary (SDL2)
thirdparty/       cross-build scripts for FreeType and HarfBuzz
dist/             launcher script and launcher configs
```

`crates/core` is [Plato](https://github.com/baskerville/plato) with the
e-reader removed — no document backends, library, or reader views — keeping
its framebuffer drivers, touch handling, fonts, and widgets. Patches to it are
kept minimal so upstream changes can still be merged.

## License

AGPL-3.0-or-later, inherited from Plato. See `LICENSE-AGPLv3`.
