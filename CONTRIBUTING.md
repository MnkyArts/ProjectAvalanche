# Contributing to Project Avalanche

Thanks for helping. Project Avalanche is a native PC port of SSX (2012): the game's formats and behaviour are
decoded from the retail Xbox 360 disc and re-implemented in Rust. The most useful contributions are:

- **Bug reports** with the steps, the build and the log ([report a bug](https://github.com/MnkyArts/ProjectAvalanche/issues/new?template=bug_report.yml)).
- **Accuracy reports**: something that behaves differently from the original game, with a reference such as a
  video of the Xbox 360 or PS3 version ([report a difference](https://github.com/MnkyArts/ProjectAvalanche/issues/new?template=accuracy.yml)).
- **Decoding a `TODO(guess)`**: the code marks every place where the port approximates instead of doing exactly
  what the game does. Each marker says what is guessed, what is known and what would settle it. Findings and
  pull requests that settle one are very welcome ([share a finding](https://github.com/MnkyArts/ProjectAvalanche/issues/new?template=decoding.yml)).

Questions and help with the setup: the [Discord server](https://discord.com/invite/XrFGQEfwdJ).

## Ground rules

- **No game data.** Never attach or commit the ISO, extracted files, the executable, dumps of it or other
  copyrighted material, not even small parts. Screenshots, short videos and addresses are fine.
- **Evidence over guesses.** Say how you know: the function or data address in the Xbox 360 executable, the file on
  the disc, a measurement on the original hardware. If a change still has to approximate, it keeps or adds a
  `TODO(guess)` marker (below).
- Be kind and constructive; the [Code of Conduct](CODE_OF_CONDUCT.md) applies everywhere in the project.

## Building and checking

Build instructions are in the [README](README.md#build-from-source). Before you open a pull request, run in
`Engine/`:

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

The CI's **fast check** runs these on Linux (with `cargo nextest`) and the movie decoder's sandbox, on every pull
request; its result is the required check `CI`. The full Windows + Linux build, the dedicated server and the downloads
run **only** on a deliberate snapshot or a manual dispatch — never on a pull request or a merge.
Draft pull requests run no CI until they are marked ready for review.

## Code conventions

- Rust 2024, formatted by `rustfmt` (`Engine/rustfmt.toml`, width 120); clippy clean with `-D warnings`.
- Parsers read from `&[u8]` with bounds checks and return errors: no panics or unwraps on data from the disc.
- Name things after what the data is; unknown fields stay in the structure as `unk_*`.
- **Guess markers**: every guess, approximation or stand-in for undecoded game behaviour gets a comment at the code
  site, readable on its own:

  ```rust
  // TODO(guess): <what is guessed>; <what is known: addresses, names, numbers, what was tried>; settle: <what would settle it>
  ```

  A change that decodes the behaviour removes the marker.
- **Port choices**: a decision of the port's own where the original has nothing to decode (the PC's keyboard, mouse,
  windows and files, aspect ratios wider than 16:9, the launcher, mods, online play and servers, engine mechanics
  with no console counterpart) gets a comment of its own:

  ```rust
  // PORT(choice): <the choice and its facts>; <what the console had instead>
  ```

  A choice that replaces undecoded game behaviour is a guess, not a port choice.
- The published code carries no comments except these markers and the command-line help texts. Explain your change
  in the pull request's description instead; reviewers keep what matters.

## Pull requests

- Target `main`. It is the trunk: every pull request and every snapshot lands there. When a version is complete a
  short-lived `release/X.Y` branch is cut for its release candidates; it takes only fixes for blockers, and those go to
  `main` first.
- One topic per pull request; link the issue or name the marker it settles.
- Describe what you changed, how you verified it (the checks, and what you saw in the game) and what is left open.
- Keep the title a short sentence: it becomes the commit's subject.
- A pull request is merged once the check `CI` is green and a maintainer approved it.

**Review.** Maintainers check the **whole** diff — every hunk and test — against the original executable and disc. A
pull request that adds a new unresolved `TODO(guess)`, an invented behaviour, or code that does not build on the
current `main` is not merged as-is. The verified behaviour is ported into the development tree first. Then either the
clean pull request is squash-merged, or, when the ported version differs, it lands with the next snapshot and your
pull request is merged on top of that snapshot (its diff is then empty), so it shows as merged with your authorship.
Either way you are credited, in the commit and in the snapshot's notes.

**How changes land.** The code here is published as snapshots of the project's working tree, each a commit
`Snapshot build <n>: …` on `main`. A snapshot runs the full Windows and Linux matrix, builds the downloads and, from
0.5 on, becomes a dev build that launchers on the dev channel can update to. A release candidate is one of those
builds; the release is the candidate's own files, unchanged, so nothing is built twice. Snapshots are deliberate, not
one per change, and the full matrix runs only on a snapshot and on a manual dispatch, never per pull request or merge.

## License

By contributing you agree that your contribution is licensed under the project's terms: the
[GNU General Public License, version 3 or later](LICENSE), with the additional permission for mods in
[LICENSING.md](LICENSING.md).
