# 0001: Use Iced for the user interface

- Status: Accepted
- Date: 2026-11-29

## Context

ChillMelon needs a cross-platform desktop interface for managing ChilloutVR mods. The project favours Rust and keeping
external dependencies to a minimum. The original CVRMelonAssistant uses Windows-only WPF.

## Decision

Use [Iced](https://iced.rs/) for ChillMelon's user interface.

Iced allows the interface to be written in Rust and rendered without a WebView. This avoids an external browser-engine
runtime dependency and is expected to use less memory than a WebView-based interface. Iced still has its own Rust and
platform dependencies; it does not eliminate external dependencies.

## Alternatives considered

- [Tauri](https://tauri.app/): familiar to the project owner and flexible for building interfaces with web technology,
  but requires a platform WebView and a separate web-based frontend.
- Other Rust UI libraries, including egui and Slint, were considered but were not shortlisted for this decision.

## Consequences

- Contributors will build the UI in Rust using Iced and learn its programming model.
- Packaging must account for Iced's platform and graphics requirements and be tested on supported platforms.
- Lower memory use and fewer external runtime dependencies are expectations, not measured results. Compare equivalent
  builds and their runtime dependencies if these become important constraints.
