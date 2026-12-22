# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.5.5](https://github.com/cyruscook/cloudcover/compare/cloudcover-site-data-v0.5.4...cloudcover-site-data-v0.5.5) - 2026-12-22

### Other

- Enforce atomic release admission and report known Terraform deferrals ([#128](https://github.com/cyruscook/cloudcover/pull/128))

## [0.5.3](https://github.com/cyruscook/cloudcover/compare/cloudcover-site-data-v0.5.2...cloudcover-site-data-v0.5.3) - 2026-12-12

### Other

- Show unresolved Terraform calls in the explorer ([#130](https://github.com/cyruscook/cloudcover/pull/130))

## [0.4.0](https://github.com/cyruscook/cloudcover/compare/cloudcover-site-data-v0.3.6...cloudcover-site-data-v0.4.0) - 2026-11-25

### Other

- Show known policy blockers in the CloudCover data browser ([#98](https://github.com/cyruscook/cloudcover/pull/98))

## [0.3.0](https://github.com/cyruscook/cloudcover/compare/cloudcover-site-data-v0.2.3...cloudcover-site-data-v0.3.0) - 2026-11-05

### Other

- Reject unresolved AWS caller IAM authorization ([#65](https://github.com/cyruscook/cloudcover/pull/65))

## [0.2.2](https://github.com/cyruscook/cloudcover/compare/cloudcover-site-data-v0.2.1...cloudcover-site-data-v0.2.2) - 2026-10-25

### Other

- update Cargo.lock dependencies

## [0.2.0](https://github.com/cyruscook/cloudcover/compare/cloudcover-site-data-v0.1.9...cloudcover-site-data-v0.2.0) - 2026-10-11

### Other

- Add primary-source FAS permission catalog and expansion ([#31](https://github.com/cyruscook/cloudcover/pull/31))
- Fix SDK service aliases and Terraform security group rule mappings ([#33](https://github.com/cyruscook/cloudcover/pull/33))
- Replace IAM action tables with SAR permission references ([#32](https://github.com/cyruscook/cloudcover/pull/32))
- Fix missing Terraform load balancer and S3 upload permissions ([#29](https://github.com/cyruscook/cloudcover/pull/29))

### Added

- Publish FAS applicability, AWS citations, transitive provenance, and coverage alongside API permissions and distribute the checked-in supplement.

### Fixed

- Resolve Terraform service aliases through the AWS provider so load balancers and other aliased services retain their API and IAM mappings.

## [0.1.2](https://github.com/cyruscook/cloudcover/compare/cloudcover-site-data-v0.1.1...cloudcover-site-data-v0.1.2) - 2026-09-23

### Other

- release v0.1.1 ([#2](https://github.com/cyruscook/cloudcover/pull/2))

## [0.1.1](https://github.com/cyruscook/cloudcover/compare/cloudcover-site-data-v0.1.0...cloudcover-site-data-v0.1.1) - 2026-09-22

### Other

- release v0.1.1 ([#1](https://github.com/cyruscook/cloudcover/pull/1))
