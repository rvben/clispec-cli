# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/).

## [0.3.2](https://github.com/rvben/clispec-cli/compare/v0.3.1...v0.3.2) - 2026-12-10

### Fixed

- **score**: match a nested command only below its own parent ([f835ec5](https://github.com/rvben/clispec-cli/commit/f835ec573948421a7fbb7919a7ea46e702fbb520))

## [0.3.1](https://github.com/rvben/clispec-cli/compare/v0.3.0...v0.3.1) - 2026-12-01

### Added

- **nix**: add reproducible package and native checks ([5642b2c](https://github.com/rvben/clispec-cli/commit/5642b2cc17ea56c3f6c708052531dddbb17f86cf))

### Fixed

- **score**: judge piped output by the CI default only as an addition ([23b74b8](https://github.com/rvben/clispec-cli/commit/23b74b8f1d966f8692b23d744e8c1f1ee5c6ec32))
- **schema**: accept a CI default declared without its markers ([98c6a04](https://github.com/rvben/clispec-cli/commit/98c6a0458891fb747c1e79c7fb6f0f276dbad2b9))
- **score**: take a declared CI default the scorer cannot parse as declared ([afb5275](https://github.com/rvben/clispec-cli/commit/afb5275b74a45db36b0e66e70f03513bda564d0a))
- **nix**: take the package homepage from the repository URL ([80dc5e2](https://github.com/rvben/clispec-cli/commit/80dc5e2f75d2900dab473d10bb776cd8fd4d5b6b))
- **score**: read declared CI markers by the schema's rule ([02208cc](https://github.com/rvben/clispec-cli/commit/02208cce9347c65621d8b097442536c097577b58))
- **score**: never run a command the schema declares state-changing ([0888754](https://github.com/rvben/clispec-cli/commit/0888754de69db72c5f8a0e81414a3f0592e10d88))
- **score**: start the probe timeout before feeding stdin ([b52de41](https://github.com/rvben/clispec-cli/commit/b52de41da2aafe1d57afd2d5edf3a6826111bd2e))
- **score**: require one exit-code contract on every error kind ([075aa4a](https://github.com/rvben/clispec-cli/commit/075aa4aed2959799c75b745583d901a135bed99d))
- emit JSON under CI in auto output mode ([6a37fc1](https://github.com/rvben/clispec-cli/commit/6a37fc1e0f8896aae022c73f39e245087cb92ecb))
- **score**: never run a mutating command found through `--` or help ([8b3f194](https://github.com/rvben/clispec-cli/commit/8b3f194adad94791c71bfca1ee9440ee26510ba1))
- **schema**: model CI output and exit passthrough ([9bbe09c](https://github.com/rvben/clispec-cli/commit/9bbe09c95106a32e9b9d7a1877330591e98c2090))
- **release**: use package version in dry runs ([cf1578c](https://github.com/rvben/clispec-cli/commit/cf1578ca388f090c032746c387ad545e69ade35d))
- **ci**: install pinned Rust components ([7bc6149](https://github.com/rvben/clispec-cli/commit/7bc6149f49b201afadb8fb5d8426d146058b3fdf))
- **release**: upload only current tag artifacts ([2ecac47](https://github.com/rvben/clispec-cli/commit/2ecac4778ef5adb4875be09127941f19353bcd94))

## [0.3.0](https://github.com/rvben/clispec-cli/compare/v0.2.10...v0.3.0) - 2026-08-13

### Added

- Score canonical clispec v0.3 effects, cardinality, pagination, streams, opaque output, confirmation, and schema contracts.
- Prefer explicit offline-safe examples when probing commands.
- Add a CI self-score gate requiring 24/24 Excellent.

### Changed

- Align format, structured-output, and bounded-output checks with clispec v0.3.
















## [0.2.10](https://github.com/rvben/clispec-cli/compare/v0.2.9...v0.2.10) - 2026-07-01

### Added

- **scorer**: accept a declared human piped-output default ([b06421f](https://github.com/rvben/clispec-cli/commit/b06421f2b046efb2ed61df73d0d387f97a96c137))

## [0.2.9](https://github.com/rvben/clispec-cli/compare/v0.2.8...v0.2.9) - 2026-07-01

### Fixed

- **scorer**: scope the confirmation-bypass check to commands that prompt ([b650a91](https://github.com/rvben/clispec-cli/commit/b650a916955859de2517c82fc928013ed7a0a7c8))

## [0.2.8](https://github.com/rvben/clispec-cli/compare/v0.2.7...v0.2.8) - 2026-07-01

### Added

- **scorer**: probe a command's declared example for output checks ([ea0fef4](https://github.com/rvben/clispec-cli/commit/ea0fef44140d353f24d396adc8f3fac30dcdc336))

## [0.2.7](https://github.com/rvben/clispec-cli/compare/v0.2.6...v0.2.7) - 2026-06-28

### Added

- **cli**: agent-friendly output and structured errors ([c56115e](https://github.com/rvben/clispec-cli/commit/c56115e1232060dd9a11df895e18b07c41733649))

## [0.2.6](https://github.com/rvben/clispec-cli/compare/v0.2.5...v0.2.6) - 2026-06-27

### Fixed

- **scorer**: skip meta commands in schema-based discovery ([83ffd63](https://github.com/rvben/clispec-cli/commit/83ffd6377f8c21b14f27cd6c6f8f11fbfe10807e))
- **runner**: enforce a generous probe timeout that preserves output ([be9fcdb](https://github.com/rvben/clispec-cli/commit/be9fcdb43ed9b194db59967a7efa7e974ee9f97d))

## [0.2.5](https://github.com/rvben/clispec-cli/compare/v0.2.4...v0.2.5) - 2026-06-20

### Added

- **schema**: fill missing output_fields for schema command ([ab76f95](https://github.com/rvben/clispec-cli/commit/ab76f95050deadeed54642c2b77053e3cd7f4818))

## [0.2.4](https://github.com/rvben/clispec-cli/compare/v0.2.3...v0.2.4) - 2026-06-20

### Fixed

- **checks**: probe table as well as text for explicit human format ([4b29ae4](https://github.com/rvben/clispec-cli/commit/4b29ae42c0b54c05cf9b4f2abc4c40a95e8996b0))
- **checks**: treat per-kind exit_code as optional per the published schema ([b498233](https://github.com/rvben/clispec-cli/commit/b49823308b81882dbeaa7874fd8eee776289ce1a))
- **checks**: find confirmation bypass flags on nested subcommands ([688d48c](https://github.com/rvben/clispec-cli/commit/688d48c8fe47d02e3a0c605950a8762dd1a86c21))
- **scorer**: discover probe subcommands inside nested schema arrays ([2e55d3a](https://github.com/rvben/clispec-cli/commit/2e55d3ad042669056c1c6fd43cf95dc6c073de55))

## [0.2.3](https://github.com/rvben/clispec-cli/compare/v0.2.2...v0.2.3) - 2026-06-11

### Added

- **checks**: cite the conformance checklist item behind every check ([e8e9b5d](https://github.com/rvben/clispec-cli/commit/e8e9b5db819f3b29cce2b548670d4e056ad44291))

## [0.2.2](https://github.com/rvben/clispec-cli/compare/v0.2.1...v0.2.2) - 2026-06-11

### Added

- **checks**: treat declared outcome exits as success in output checks ([e7fe906](https://github.com/rvben/clispec-cli/commit/e7fe906d3ba6138ff92d4a2f329c5374234c5ee7))

## [0.2.1](https://github.com/rvben/clispec-cli/compare/v0.2.0...v0.2.1) - 2026-06-11

### Added

- **checks**: accept bypass flag declared in schema args ([5ea9af3](https://github.com/rvben/clispec-cli/commit/5ea9af362561a75615e114892309b5128f6cd299))

### Fixed

- **checks**: drop init-command check and accept promptless tools for --yes ([c7d0219](https://github.com/rvben/clispec-cli/commit/c7d0219f69de27ee51570962f9eb442fc1ad140a))

## [0.2.0](https://github.com/rvben/clispec-cli/compare/v0.1.5...v0.2.0) - 2026-06-11

### Added

- score against spec v0.2 ([42f26d5](https://github.com/rvben/clispec-cli/commit/42f26d56fbe9682e2a01e308a0e92f97b94b031e))
- **schema_cmd**: declare output_fields for score command ([8de7a63](https://github.com/rvben/clispec-cli/commit/8de7a63f75987626d7d2dc9c3723942895098e4d))
- **schema**: validate target output against bundled clispec v0.1 schema ([ccef4c1](https://github.com/rvben/clispec-cli/commit/ccef4c1195da1a4a2e7188e51ebe299d10d6b22e))

### Fixed

- **checks**: accept empty global_args and require non-empty text output ([27262b2](https://github.com/rvben/clispec-cli/commit/27262b2b1232f42ea57dc2e1ccbd71bfa172eae9))
- **schema_cmd**: emit type field for args in self-described schema ([0967e04](https://github.com/rvben/clispec-cli/commit/0967e04c82254040729ea5dffc26b4c428fc9e34))
- **scorer**: use checked_div for percentage calculation ([742c6ed](https://github.com/rvben/clispec-cli/commit/742c6ed1ed1c579f4890a4edcf9b1a5b0019a8f5))
- revert to standard x-access-token git clone for homebrew ([2929826](https://github.com/rvben/clispec-cli/commit/2929826aea73dc3cbd00ba99b0f8b5a4072b0bc2))
- use GitHub API instead of git push for homebrew formula updates ([29db86f](https://github.com/rvben/clispec-cli/commit/29db86f933774b0913304d0a0efd39aa26546020))
- use username:token format for homebrew tap push ([7f6f948](https://github.com/rvben/clispec-cli/commit/7f6f948cfadc3fb708d7b45eaeefca152f0cb28d))

## [0.1.5](https://github.com/rvben/clispec-cli/compare/v0.1.4...v0.1.5) - 2026-04-03

### Fixed

- prefer simple noun-list commands in subcommand discovery ([93fdc23](https://github.com/rvben/clispec-cli/commit/93fdc23d1772e8803ecaf6a054dc5992f3f5b74b))

## [0.1.4](https://github.com/rvben/clispec-cli/compare/v0.1.3...v0.1.4) - 2026-04-03

### Fixed

- check subcommand help for flags, probe init command directly ([b145038](https://github.com/rvben/clispec-cli/commit/b1450385432073da53f197e6f75c8a823920248d))

## [0.1.3](https://github.com/rvben/clispec-cli/compare/v0.1.2...v0.1.3) - 2026-04-03

### Fixed

- remove duplicate JSON in TTY mode, improve subcommand discovery ([bb0f0df](https://github.com/rvben/clispec-cli/commit/bb0f0df17b947a50420290b91386fbd4477b3ec0))

## [0.1.2](https://github.com/rvben/clispec-cli/compare/v0.1.1...v0.1.2) - 2026-04-03

### Added

- add PyPI publishing via maturin ([1f86828](https://github.com/rvben/clispec-cli/commit/1f86828698e3b209f792e9199a9a62452dc92da6))

## [0.1.1] - 2026-04-03

### Added

- support --output/-o/--format as JSON flag alternatives ([407edaa](https://github.com/rvben/clispec-cli/commit/407edaaa6090a49d423109241cafaeccb22dae84))
- add integration tests and README ([6af0e86](https://github.com/rvben/clispec-cli/commit/6af0e86dfb966d272b49f9468a4a78e58e258d79))
- add schema command for self-compliance ([ab79875](https://github.com/rvben/clispec-cli/commit/ab7987592fa21ce9fb9f46aafa6139af59374639))
- add scorer and display modules ([194f73a](https://github.com/rvben/clispec-cli/commit/194f73a84f8c38c7204d00f5d22498baef909b4a))
- implement all 6 principle check modules ([945df11](https://github.com/rvben/clispec-cli/commit/945df110973406a1b77edd27f00c4e5657aadfb5))
- add check types and stub modules for all 6 principles ([dab9b47](https://github.com/rvben/clispec-cli/commit/dab9b47d449a091367a5100f5511cb70764d1cf9))
- add help parser for detecting flags and subcommands ([1cbff7b](https://github.com/rvben/clispec-cli/commit/1cbff7bf9397d002c8c84f23067f25e98f6ad045))
- add runner module for executing target binaries ([f1f6829](https://github.com/rvben/clispec-cli/commit/f1f68295ac4fd89e295ef9c7705319599ffaa724))
- scaffold clispec-cli project ([46dfb59](https://github.com/rvben/clispec-cli/commit/46dfb596430705d67fa12ff38e16fcc7ba6d3f10))
