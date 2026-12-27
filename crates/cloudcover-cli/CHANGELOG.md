# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.5.10](https://github.com/cyruscook/cloudcover/compare/cloudcover-cli-v0.5.9...cloudcover-cli-v0.5.10) - 2026-12-27

### Other

- Guard changed Bedrock inference authorization scope ([#146](https://github.com/cyruscook/cloudcover/pull/146))
- Preserve Payments policy holds across reviewed SAR evidence refreshes ([#144](https://github.com/cyruscook/cloudcover/pull/144))

## [0.5.9](https://github.com/cyruscook/cloudcover/compare/cloudcover-cli-v0.5.8...cloudcover-cli-v0.5.9) - 2026-12-26

### Other

- Block incomplete streaming policies and restore historical RPC evidence ([#142](https://github.com/cyruscook/cloudcover/pull/142))
- Preserve Assurance policy holds across SAR evidence refreshes ([#114](https://github.com/cyruscook/cloudcover/pull/114))

## [0.5.8](https://github.com/cyruscook/cloudcover/compare/cloudcover-cli-v0.5.7...cloudcover-cli-v0.5.8) - 2026-12-25

### Other

- Restore missing historical SageMaker HTTP/2 operation evidence ([#140](https://github.com/cyruscook/cloudcover/pull/140))

## [0.5.5](https://github.com/cyruscook/cloudcover/compare/cloudcover-cli-v0.5.4...cloudcover-cli-v0.5.5) - 2026-12-22

### Other

- Enforce atomic release admission and report known Terraform deferrals ([#128](https://github.com/cyruscook/cloudcover/pull/128))

## [0.5.4](https://github.com/cyruscook/cloudcover/compare/cloudcover-cli-v0.5.3...cloudcover-cli-v0.5.4) - 2026-12-13

### Other

- Report CLI version and bundled provider provenance offline ([#124](https://github.com/cyruscook/cloudcover/pull/124))

## [0.5.2](https://github.com/cyruscook/cloudcover/compare/cloudcover-cli-v0.5.1...cloudcover-cli-v0.5.2) - 2026-12-06

### Fixed

- *(cli)* handle reviewed role-policy attachment lifecycle ([#127](https://github.com/cyruscook/cloudcover/pull/127))
- *(cli)* report all missing Terraform lifecycle references ([#121](https://github.com/cyruscook/cloudcover/pull/121))

## [0.5.1](https://github.com/cyruscook/cloudcover/compare/cloudcover-cli-v0.5.0...cloudcover-cli-v0.5.1) - 2026-12-03

### Added

- *(terraform)* select lifecycle operations for permission exports ([#112](https://github.com/cyruscook/cloudcover/pull/112))

### Other

- Preserve installed Cloud Extension identity before SAR aliases ([#110](https://github.com/cyruscook/cloudcover/pull/110))

## [0.5.0](https://github.com/cyruscook/cloudcover/compare/cloudcover-cli-v0.4.1...cloudcover-cli-v0.5.0) - 2026-12-02

### Added

- analyze Python boto3 and Ruby AWS SDK v3 client calls ([#106](https://github.com/cyruscook/cloudcover/pull/106))

## [0.4.1](https://github.com/cyruscook/cloudcover/compare/cloudcover-cli-v0.4.0...cloudcover-cli-v0.4.1) - 2026-12-02

### Other

- Hold incomplete Assurance operation authorization ([#105](https://github.com/cyruscook/cloudcover/pull/105))
- Reject AppConfig Cloud Extension IAM identity collisions ([#103](https://github.com/cyruscook/cloudcover/pull/103))

## [0.4.0](https://github.com/cyruscook/cloudcover/compare/cloudcover-cli-v0.3.6...cloudcover-cli-v0.4.0) - 2026-11-25

### Fixed

- *(terraform)* reject unsupported list query input ([#101](https://github.com/cyruscook/cloudcover/pull/101))

### Other

- Guard reviewed SAR drift dispositions and preserve legacy policies ([#90](https://github.com/cyruscook/cloudcover/pull/90))
- Guard SAR drift and review conditional direct authorization ([#89](https://github.com/cyruscook/cloudcover/pull/89))

## [0.3.6](https://github.com/cyruscook/cloudcover/compare/cloudcover-cli-v0.3.5...cloudcover-cli-v0.3.6) - 2026-11-19

### Other

- Fix Terraform root analysis when no module manifest is generated ([#85](https://github.com/cyruscook/cloudcover/pull/85))

## [0.3.4](https://github.com/cyruscook/cloudcover/compare/cloudcover-cli-v0.3.3...cloudcover-cli-v0.3.4) - 2026-11-17

### Other

- Add versioned AWS SDK lib-dynamodb support ([#76](https://github.com/cyruscook/cloudcover/pull/76))

## [0.3.0](https://github.com/cyruscook/cloudcover/compare/cloudcover-cli-v0.2.3...cloudcover-cli-v0.3.0) - 2026-11-05

### Other

- Reject unresolved AWS caller IAM authorization ([#65](https://github.com/cyruscook/cloudcover/pull/65))

### Fixed

- Restore modern Go S3 policy generation with explicit warnings for conservatively included directory-session permissions; preserve failure for unrelated unresolved authorization.

## [0.2.2](https://github.com/cyruscook/cloudcover/compare/cloudcover-cli-v0.2.1...cloudcover-cli-v0.2.2) - 2026-10-25

### Other

- Retain unresolved SDK operations and reject incomplete policies ([#51](https://github.com/cyruscook/cloudcover/pull/51))

## [0.2.0](https://github.com/cyruscook/cloudcover/compare/cloudcover-cli-v0.1.9...cloudcover-cli-v0.2.0) - 2026-10-11

### Other

- Add primary-source FAS permission catalog and expansion ([#31](https://github.com/cyruscook/cloudcover/pull/31))

### Added

- Include possible FAS permissions in JSON/HCL policies and report applicability review and unknown supplement coverage on stderr.

## [0.1.7](https://github.com/cyruscook/cloudcover/compare/cloudcover-cli-v0.1.6...cloudcover-cli-v0.1.7) - 2026-10-04

### Other

- Publish javascript and typescript crates ([#19](https://github.com/cyruscook/cloudcover/pull/19))

## [0.1.4](https://github.com/cyruscook/cloudcover/compare/cloudcover-cli-v0.1.3...cloudcover-cli-v0.1.4) - 2026-09-25

### Other

- Fix unhandled services ([#8](https://github.com/cyruscook/cloudcover/pull/8))

## [0.1.1](https://github.com/cyruscook/cloudcover/compare/cloudcover-cli-v0.1.0...cloudcover-cli-v0.1.1) - 2026-09-22

### Other

- Add cargo binstall support
- Resolve Terraform provider local names
