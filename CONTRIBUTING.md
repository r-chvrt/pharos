# Contributing to Pharos

## Open an issue

For a possible vulnerability, follow [SECURITY.md](SECURITY.md) and keep the details private.

Search [existing issues](https://github.com/r-chvrt/pharos/issues) first. If you find a match, add any new information there. Otherwise, [choose a form](https://github.com/r-chvrt/pharos/issues/new/choose).

- **Bug report.** Include the Pharos version, operating system, steps to reproduce, expected result and actual result. For a source build, include the commit hash.
- **Feature request.** Describe the task, where the current workflow falls short and which alternatives you tried.

Remove secrets, personal data and identifying server details from logs and screenshots.

## Submit a pull request

1. Fork the repository and create a branch from `main`. Keep the change focused.
2. Follow the [development guide](docs/development.md) to install prerequisites and build Pharos.
3. Write identifiers and comments in English. Add or update tests for changes in behaviour.
4. For a user-visible change, update [CHANGELOG.md](CHANGELOG.md) and both user guides ([English](docs/index.md) and [French](docs/fr.md)). Add or update interface strings in all seven languages (EN, FR, ES, DE, PT-BR, IT and NL).
5. Run the checks below from the repository root.
6. Push your branch and open a pull request against `main`. Fill in the [template](.github/PULL_REQUEST_TEMPLATE.md), link any related issue and explain how you tested the change. Mention any checks you could not run.

## Checks

```sh
bun run check
bun run lint
bun test
bun run build
cargo fmt --all -- --check
cargo clippy -p pharos-core --all-targets -- -D warnings
cargo test -p pharos-core
```

## License

Contributions are distributed under the project’s [GPL-3.0-or-later license](LICENSE).
