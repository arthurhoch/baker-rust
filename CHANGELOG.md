# Changelog

## 0.2.2

- Enable automatic merging for Dependabot updates to Cargo dependencies and GitHub Actions after the required checks pass.
- Require signed Alpine and Wolfi package tests on x86_64 and ARM64 before merging.
- Update CodeQL and the installer used for dependency audits.
- Build and test the macOS ARM64 binary on macOS 26.

This maintenance release keeps the same CLI and recipe format. The prebuilt packages run without Python, so CI jobs can skip interpreter setup and pip downloads.

## 0.2.1

- Update AES, EAX and SHA-2 together and use the operating system's random source through EAX. Existing BakerCM keys and encrypted recipes keep their format.
- Group future RustCrypto updates in Dependabot and update the CI installer.
- Verify that modified ciphertext is rejected.

Like 0.2.0, the prebuilt CLI runs without Python. Minimal containers and CI jobs can render templates without installing an interpreter or downloading Python packages.

## 0.2.0

Baker Rust renders configuration files without Python. Use it in minimal
containers where installing Python is impractical, or in CI jobs where template
rendering would be the only Python step. A prebuilt binary lets the job skip
interpreter setup, virtual environment creation and pip downloads.

- Install signed Alpine and Wolfi APKs on x86_64 and ARM64, including Chainguard wolfi-base.
- Run instructions in recipe order, apply Unix ownership and permissions, and preserve escaped placeholders.
- Read INI defaults, interpolated variables and indented multiline values.
- Support anonymous FTP and FTPS through optional curl and keep HTTP credentials scoped to the configured origin.
- Read existing BakerCM AES-EAX secrets and honor the configured encoding.
- Show per-command help and reject malformed recipes, invalid arguments and corrupt ciphertext.

Scripts that parse genkey or configs output should read their own credentials
instead. These commands now hide keys and authorization headers. Inline
encryption still echoes the input for BakerCM compatibility.

## 0.1.0

Initial Rust CLI and x86_64 package repositories.
