# Contributing

Thank you for helping. To list a program, read [how to add an app](docs/add-an-app.md).

## Changes to the app or the scripts

1. Fork the repository and branch from `dev`.
2. Make one change per pull request.
3. Run the checks.
4. Open the pull request against `dev`.

```sh
python3 scripts/library.py check
python3 -m unittest discover -s scripts
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

To run StoreWiz against a library on your own computer, set `STOREWIZ_TEST=1`. It then also accepts `http://127.0.0.1` addresses.

Say in the pull request what you tried and on which system. By contributing you agree that your work is licensed under Apache-2.0.

Everyone here follows the [code of conduct](CODE_OF_CONDUCT.md).
