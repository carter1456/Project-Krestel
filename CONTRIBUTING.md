# Contributing to Project Krestel

Thanks for helping build Krestel! This is a defensive, **receive-only** RF situational-awareness project. Before you open a PR, please read the guidelines below.

## Ground rules

- **Receive-only is non-negotiable.** No pull request may add transmit capability, active scanning, BLE advertising, Wi-Fi injection/deauth, serial command handling, or any code that could flip Krestle into an attacker tool. The `scripts/audit-rx-only.sh` check enforces this in CI and must pass.
- **Defensive use only.** Krestle is for monitoring radio activity you are legally allowed to observe. Follow local RF, Wi-Fi, and cellular laws.
- **No secrets.** Never commit API keys, tokens, passwords, or private keys. Use `.env` locally (it's gitignored).
- **Tests required.** New detection logic or daemon features need unit/integration test coverage. Firmware core changes need host test coverage (`pio test -e native`).

## How to contribute

1. **Fork** the repo and create a feature branch from `main`.
2. **Make your change** — one logical change per PR, keep it small and reviewable.
3. **Run the checks locally** before pushing:
   ```bash
   # Firmware host tests
   cd firmware/krestel-rf && pio test -e native

   # Receive-only audit
   bash scripts/audit-rx-only.sh

   # Daemon tests
   cd daemon/kresteld && cargo test

   # Web demo sanity
   test -f krestel-web-demo.html
   ```
4. **Open a PR** with a clear title and description. Link any related issue.
5. **Address review feedback** — CI must be green before merge.

## Where to start

Good first issues:
- Improving the web dashboard UI/UX
- Adding detection rules for new radio signatures
- Expanding the bench simulator with more replay scenarios
- Documentation fixes (wiring, power budget, bring-up steps)
- Translating README/docs into other languages

## Questions?

Open an issue or start a discussion. Thanks for keeping Krestel honest and receive-only.
