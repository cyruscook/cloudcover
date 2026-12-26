# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.5.9](https://github.com/cyruscook/cloudcover/compare/cloudcover-terraform-provider-aws-v0.5.8...cloudcover-terraform-provider-aws-v0.5.9) - 2026-12-26

### Other

- Block incomplete streaming policies and restore historical RPC evidence ([#142](https://github.com/cyruscook/cloudcover/pull/142))

## [0.5.8](https://github.com/cyruscook/cloudcover/compare/cloudcover-terraform-provider-aws-v0.5.7...cloudcover-terraform-provider-aws-v0.5.8) - 2026-12-25

### Other

- Restore missing historical SageMaker HTTP/2 operation evidence ([#140](https://github.com/cyruscook/cloudcover/pull/140))

## [0.5.5](https://github.com/cyruscook/cloudcover/compare/cloudcover-terraform-provider-aws-v0.5.4...cloudcover-terraform-provider-aws-v0.5.5) - 2026-12-22

### Other

- Enforce atomic release admission and report known Terraform deferrals ([#128](https://github.com/cyruscook/cloudcover/pull/128))

## [0.5.2](https://github.com/cyruscook/cloudcover/compare/cloudcover-terraform-provider-aws-v0.5.1...cloudcover-terraform-provider-aws-v0.5.2) - 2026-12-06

### Fixed

- *(cli)* handle reviewed role-policy attachment lifecycle ([#127](https://github.com/cyruscook/cloudcover/pull/127))

## [0.5.1](https://github.com/cyruscook/cloudcover/compare/cloudcover-terraform-provider-aws-v0.5.0...cloudcover-terraform-provider-aws-v0.5.1) - 2026-12-03

### Other

- Update AWS SDK Go v2 mapping data ([#108](https://github.com/cyruscook/cloudcover/pull/108))

## [0.4.1](https://github.com/cyruscook/cloudcover/compare/cloudcover-terraform-provider-aws-v0.4.0...cloudcover-terraform-provider-aws-v0.4.1) - 2026-12-02

### Other

- Update AWS SDK Go v2 mapping data ([#91](https://github.com/cyruscook/cloudcover/pull/91))

## [0.4.0](https://github.com/cyruscook/cloudcover/compare/cloudcover-terraform-provider-aws-v0.3.6...cloudcover-terraform-provider-aws-v0.4.0) - 2026-11-25

### Other

- Fix tag overreach in Terraform AWS 6.74 list mappings ([#100](https://github.com/cyruscook/cloudcover/pull/100))
- Update AWS SDK Go v2 mapping data ([#86](https://github.com/cyruscook/cloudcover/pull/86))

## [0.3.5](https://github.com/cyruscook/cloudcover/compare/cloudcover-terraform-provider-aws-v0.3.4...cloudcover-terraform-provider-aws-v0.3.5) - 2026-11-18

### Other

- Update AWS SDK Go v2 mapping data ([#78](https://github.com/cyruscook/cloudcover/pull/78))

## [0.3.2](https://github.com/cyruscook/cloudcover/compare/cloudcover-terraform-provider-aws-v0.3.1...cloudcover-terraform-provider-aws-v0.3.2) - 2026-11-17

### Other

- Update AWS SDK Go v1 mapping data ([#53](https://github.com/cyruscook/cloudcover/pull/53))

## [0.3.1](https://github.com/cyruscook/cloudcover/compare/cloudcover-terraform-provider-aws-v0.3.0...cloudcover-terraform-provider-aws-v0.3.1) - 2026-11-15

### Other

- Update AWS SDK Go v2 mapping data ([#67](https://github.com/cyruscook/cloudcover/pull/67))
- Update Terraform AWS provider permission data ([#70](https://github.com/cyruscook/cloudcover/pull/70))

## [0.3.0](https://github.com/cyruscook/cloudcover/compare/cloudcover-terraform-provider-aws-v0.2.3...cloudcover-terraform-provider-aws-v0.3.0) - 2026-11-05

### Other

- Update AWS SDK Go v2 mapping data ([#61](https://github.com/cyruscook/cloudcover/pull/61))
- Update Terraform AWS provider permission data ([#54](https://github.com/cyruscook/cloudcover/pull/54))
- Fix Terraform analyzer compatibility with Go 1.27 ([#63](https://github.com/cyruscook/cloudcover/pull/63))

## [0.2.3](https://github.com/cyruscook/cloudcover/compare/cloudcover-terraform-provider-aws-v0.2.2...cloudcover-terraform-provider-aws-v0.2.3) - 2026-10-28

### Other

- Update AWS SDK Go v2 mapping data ([#58](https://github.com/cyruscook/cloudcover/pull/58))

## [0.2.2](https://github.com/cyruscook/cloudcover/compare/cloudcover-terraform-provider-aws-v0.2.1...cloudcover-terraform-provider-aws-v0.2.2) - 2026-10-25

### Other

- Validate SDK metadata contracts and add provenance manifests ([#46](https://github.com/cyruscook/cloudcover/pull/46))
- Preserve successor snapshots when backfilling SDK histories ([#45](https://github.com/cyruscook/cloudcover/pull/45))

## [0.2.0](https://github.com/cyruscook/cloudcover/compare/cloudcover-terraform-provider-aws-v0.1.9...cloudcover-terraform-provider-aws-v0.2.0) - 2026-10-11

### Other

- Fix SDK service aliases and Terraform security group rule mappings ([#33](https://github.com/cyruscook/cloudcover/pull/33))
- Fix missing Terraform load balancer and S3 upload permissions ([#29](https://github.com/cyruscook/cloudcover/pull/29))

### Fixed

- Follow factory-bound callback fields and promoted interfaces. Restore VPC security group rule create/read/delete operations from provider 4.56.0 onward and remove permissions for the opposite rule direction.
- Recognize AWS S3 uploader helper calls and restore single-part, multipart, and cleanup operations in S3 object create/update mappings from provider 3.71.0 onward.

## [0.1.9](https://github.com/cyruscook/cloudcover/compare/cloudcover-terraform-provider-aws-v0.1.8...cloudcover-terraform-provider-aws-v0.1.9) - 2026-10-10

### Other

- Fix Terraform AWS provider tag permission leakage ([#27](https://github.com/cyruscook/cloudcover/pull/27))

## [0.1.8](https://github.com/cyruscook/cloudcover/compare/cloudcover-terraform-provider-aws-v0.1.7...cloudcover-terraform-provider-aws-v0.1.8) - 2026-10-09

### Other

- Fix Terraform provider analysis of external schema lifecycle handlers ([#23](https://github.com/cyruscook/cloudcover/pull/23))
- Fix Terraform AWS provider analysis of helper packages ([#21](https://github.com/cyruscook/cloudcover/pull/21))

## [0.1.5](https://github.com/cyruscook/cloudcover/compare/cloudcover-terraform-provider-aws-v0.1.4...cloudcover-terraform-provider-aws-v0.1.5) - 2026-09-26

### Other

- Reduce Terraform AWS analyzer memory ([#12](https://github.com/cyruscook/cloudcover/pull/12))

## [0.1.1](https://github.com/cyruscook/cloudcover/compare/cloudcover-terraform-provider-aws-v0.1.0...cloudcover-terraform-provider-aws-v0.1.1) - 2026-09-22

### Other

- Fix canonical service name generation
