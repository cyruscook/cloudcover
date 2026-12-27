# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.5.10](https://github.com/cyruscook/cloudcover/compare/cloudcover-aws-v0.5.9...cloudcover-aws-v0.5.10) - 2026-12-27

### Other

- Guard changed Bedrock inference authorization scope ([#146](https://github.com/cyruscook/cloudcover/pull/146))
- Preserve Payments policy holds across reviewed SAR evidence refreshes ([#144](https://github.com/cyruscook/cloudcover/pull/144))

## [0.5.9](https://github.com/cyruscook/cloudcover/compare/cloudcover-aws-v0.5.8...cloudcover-aws-v0.5.9) - 2026-12-26

### Other

- Block incomplete streaming policies and restore historical RPC evidence ([#142](https://github.com/cyruscook/cloudcover/pull/142))
- Preserve Assurance policy holds across SAR evidence refreshes ([#114](https://github.com/cyruscook/cloudcover/pull/114))

## [0.5.5](https://github.com/cyruscook/cloudcover/compare/cloudcover-aws-v0.5.4...cloudcover-aws-v0.5.5) - 2026-12-22

### Other

- Enforce atomic release admission and report known Terraform deferrals ([#128](https://github.com/cyruscook/cloudcover/pull/128))

## [0.5.1](https://github.com/cyruscook/cloudcover/compare/cloudcover-aws-v0.5.0...cloudcover-aws-v0.5.1) - 2026-12-03

### Other

- Preserve installed Cloud Extension identity before SAR aliases ([#110](https://github.com/cyruscook/cloudcover/pull/110))

## [0.5.0](https://github.com/cyruscook/cloudcover/compare/cloudcover-aws-v0.4.1...cloudcover-aws-v0.5.0) - 2026-12-02

### Added

- analyze Python boto3 and Ruby AWS SDK v3 client calls ([#106](https://github.com/cyruscook/cloudcover/pull/106))

## [0.4.1](https://github.com/cyruscook/cloudcover/compare/cloudcover-aws-v0.4.0...cloudcover-aws-v0.4.1) - 2026-12-02

### Other

- Hold incomplete Assurance operation authorization ([#105](https://github.com/cyruscook/cloudcover/pull/105))
- Reject AppConfig Cloud Extension IAM identity collisions ([#103](https://github.com/cyruscook/cloudcover/pull/103))
- Block incomplete Payments instrument authorization ([#102](https://github.com/cyruscook/cloudcover/pull/102))

## [0.4.0](https://github.com/cyruscook/cloudcover/compare/cloudcover-aws-v0.3.6...cloudcover-aws-v0.4.0) - 2026-11-25

### Other

- Fix tag overreach in Terraform AWS 6.74 list mappings ([#100](https://github.com/cyruscook/cloudcover/pull/100))
- Block unreviewed changes to existing PassRole context ([#97](https://github.com/cyruscook/cloudcover/pull/97))
- Block unreviewed SAR global grant transitions ([#95](https://github.com/cyruscook/cloudcover/pull/95))
- Block new PassRole paths until concrete scope is reviewed ([#94](https://github.com/cyruscook/cloudcover/pull/94))
- Fail closed on incomplete SAR resource scopes ([#93](https://github.com/cyruscook/cloudcover/pull/93))
- Guard reviewed SAR drift dispositions and preserve legacy policies ([#90](https://github.com/cyruscook/cloudcover/pull/90))
- Guard SAR drift and review conditional direct authorization ([#89](https://github.com/cyruscook/cloudcover/pull/89))

## [0.3.4](https://github.com/cyruscook/cloudcover/compare/cloudcover-aws-v0.3.3...cloudcover-aws-v0.3.4) - 2026-11-17

### Other

- Add versioned AWS SDK lib-dynamodb support ([#76](https://github.com/cyruscook/cloudcover/pull/76))

## [0.3.0](https://github.com/cyruscook/cloudcover/compare/cloudcover-aws-v0.2.3...cloudcover-aws-v0.3.0) - 2026-11-05

### Other

- Reject unresolved AWS caller IAM authorization ([#65](https://github.com/cyruscook/cloudcover/pull/65))

### Fixed

- Resolve S3 CreateSession through a reviewed s3express authorization bridge, validating catalog references and upstream conflicts without weakening unknown-authorization rejection.

## [0.2.3](https://github.com/cyruscook/cloudcover/compare/cloudcover-aws-v0.2.2...cloudcover-aws-v0.2.3) - 2026-10-28

### Other

- Preserve agentless DataSync location creation policies ([#60](https://github.com/cyruscook/cloudcover/pull/60))
- Preserve checksum-protected metadata bytes on Windows ([#55](https://github.com/cyruscook/cloudcover/pull/55))

## [0.2.2](https://github.com/cyruscook/cloudcover/compare/cloudcover-aws-v0.2.1...cloudcover-aws-v0.2.2) - 2026-10-25

### Other

- Retain unresolved SDK operations and reject incomplete policies ([#51](https://github.com/cyruscook/cloudcover/pull/51))
- Refresh the pinned SAR catalog through a daily update PR ([#49](https://github.com/cyruscook/cloudcover/pull/49))
- Pin SAR catalog inputs for reproducible offline builds ([#43](https://github.com/cyruscook/cloudcover/pull/43))

## [0.2.0](https://github.com/cyruscook/cloudcover/compare/cloudcover-aws-v0.1.9...cloudcover-aws-v0.2.0) - 2026-10-11

### Other

- Add primary-source FAS permission catalog and expansion ([#31](https://github.com/cyruscook/cloudcover/pull/31))
- Fix SDK service aliases and Terraform security group rule mappings ([#33](https://github.com/cyruscook/cloudcover/pull/33))
- Replace IAM action tables with SAR permission references ([#32](https://github.com/cyruscook/cloudcover/pull/32))
- Fix missing Terraform load balancer and S3 upload permissions ([#29](https://github.com/cyruscook/cloudcover/pull/29))

### Added

- Expand documented possible FAS dependencies from a checked-in AWS source catalog, preserving conditions, resource roles, transitive paths, and coverage status.

### Fixed

- Resolve historical SDK display names and runtime client service aliases using AWS-published operation metadata, retaining their API and IAM mappings.

## [0.1.9](https://github.com/cyruscook/cloudcover/compare/cloudcover-aws-v0.1.8...cloudcover-aws-v0.1.9) - 2026-10-10

### Other

- Fix Terraform AWS provider tag permission leakage ([#27](https://github.com/cyruscook/cloudcover/pull/27))

## [0.1.4](https://github.com/cyruscook/cloudcover/compare/cloudcover-aws-v0.1.3...cloudcover-aws-v0.1.4) - 2026-09-25

### Other

- Fix unhandled services ([#8](https://github.com/cyruscook/cloudcover/pull/8))

## [0.1.1](https://github.com/cyruscook/cloudcover/compare/cloudcover-aws-v0.1.0...cloudcover-aws-v0.1.1) - 2026-09-22

### Other

- Fix canonical service name generation
- Normalize AWS service mapping identifiers
