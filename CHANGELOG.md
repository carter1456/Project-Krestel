# Changelog

All notable changes to Project Krestel are documented here.

## [Unreleased]

### Added
- GitHub Actions CI workflow (firmware host tests, receive-only audit, Rust daemon tests, web demo validation)
- MIT LICENSE
- CONTRIBUTING.md and CODEOWNERS
- GitHub issue templates (bug report, feature request)

### Changed
- None yet

### Fixed
- None yet

## [0.1.0] — 2026-12-24

### Added
- Initial project structure: `firmware/krestel-rf`, `daemon/kresteld`, `web/`, `hardware/`, `docs/`, `scripts/`
- `krestel-web-demo.html` standalone clickable dashboard demo (fake travel data)
- `PROJECT_KRESTEL.md` full specification v2
- Firmware: portable C++ core with receive-only CC1101 guard, NDJSON encoder, ring buffer, BLE tracker, Sub-GHz adaptive detector
- Firmware host unit tests (12,696 checks passed, ASan/UBSan clean)
- Daemon: Rust 4-stage pipeline (acquisition → detection → classification → incident management), SQLite WAL storage, read-only HTTP API, pocket alert patterns
- Receive-only audit script `scripts/audit-rx-only.sh`
- Hardware: wiring diagram, power budget calculator, 12 mm backplate 3D model (FCStd/STEP/STL)
- Orbic RC400L bring-up kit: probe script, ARMv7 build script, init script
- Bench simulator `scripts/sim-sensor-pty.py` and `scripts/run-bench.sh`
