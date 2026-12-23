# Changelog

All notable changes to Dataplicity Lens will be documented here. The project follows semantic
versioning once the first public release is tagged.

## [Unreleased]

### Fixed
- Keep running libvirt guests visible when large reports need to trim other lists.
  Very large VM inventories can still be incomplete.

## [0.3.13] - 2026-11-30

### Fixed
- Allow explicit registration refresh independently of the regular reporting schedule.
  Preserve registration cooldowns and server retry deadlines across restarts.

## [0.3.12] - 2026-11-27

### Added
- Configure a TLS syslog collector by DNS name and port. Registration refresh can explicitly prove the existing host identity at its saved HTTPS origin.
- Show measured host power when available and separate power and temperature trends in the cockpit.
- Interactive shared-group dashboard with a group chooser, searchable server names, CPU/memory/storage bars, reported hardware and activity details, readable report ages, bounded pages and plain/JSON output.
- Linux cockpit **g** shortcut to open group views using the existing private publisher identity.
- Explicit demo mode and first-run terminal smoke checks. Group views remain organisation-scoped, opt-in and bounded on slow or interrupted links.

## [0.3.10] - 2026-11-04

### Added
- Configure existing rsyslog with separate logs-only credentials, verified TLS, bounded queues
  and duplicate-forwarding detection; explicit opt-out with `--no-syslog-upload`.
- Honour server-directed upload intervals from one minute to four hours, persisted across restarts.
  Longer intervals publish only the newest sample and preserve stricter retry holds.
- Add opt-in, separate non-root Linux collector/publisher services with one-way FIFO framing,
  bounded RAM-only 30-minute buffers, timed workers, minute cadence, restart-safe scheduling,
  uncapped Retry-After floors, jittered exponential backoff and paced recovery batches.
- Add explicit organisation-code setup using independent free Lens registration and the versioned Lens report API.
  Packages leave services disabled; no telemetry is transmitted until explicitly enabled.
- Include process start ticks in structured output so PID reuse is distinguishable across reports.
- Report Linux system serial/service tag, chassis and board serials, asset tag, source paths and
  explicit unavailable reasons in Hardware and schema-version-2 structured output. Use cached,
  bounded local reads without invoking privileged tools or elevating the current user.
- Record the opt-in, unprivileged collector and separately isolated publisher design for future
  fleet reporting, now implemented as separately activated reporting services.

## [0.3.9] - 2026-11-03

### Added
- Show CPU model, sockets, physical cores and logical threads in the cockpit header,
  with readable server service tags/serials alongside the OS details.
- Optional credential-free EC2/ECS host metadata and local Dell iDRAC, HPE iLO,
  IBM IMM/BMC and Lenovo management identity/address discovery.
- Optional SMART/NVMe health and PERC/StorCLI RAID volume/member states in storage details.

## [0.3.8] - 2026-11-01

### Changed
- Align coloured specialist table headers; use accurate IEC byte units and logical CPU labels.
- Show selected-item previews beside wide specialist lists, with bounded compact/full-screen details.
- Add service CPU/RSS/restart trends, instance live readings and CPU allocation gauges, scoped network
  histories/error deltas, grouped thermal trends, and storage capacity/inode gauges.
- Add log follow/pause and severity filters, dated windows and bounded new-record activity; share
  recorded-priority semantics across cockpit, specialist and health findings.
- Add summary/expanded storage and hardware inventories, human-readable VM allocations and host-RSS
  labels, process VM names, grouped system status, resolver context and certificate expiry status.
- Wrap health evidence and separate actionable findings from inspection coverage limitations.

### Fixed
- Keep VM resource inventory and preview sparklines on single rows when space permits.
- Align host resource readings with compact usage gauges and explicit memory headroom; retain
  resource rows when there are fewer workloads to display.
- Give recent flagged logs a full-width inventory row so longer entries remain readable.

## [0.3.7] - 2026-10-30

### Changed
- Improve cockpit hierarchy with quieter frames, brighter readings, semantic accents and compact
  inventory rows; keep dark-theme colours readable and retain text cues without colour.

### Added
- Turn specialist details into investigations with related evidence, collected-domain summaries,
  process-family context, thermal headroom and read-only navigation between services, logs and health.
- Add live per-device/partition read/write charts, storage device/partition context, inode pressure
  findings, persistent-filesystem priority, reserved-space context and visible deleted-open files.
- Explain network uplinks, carrier/speed/duplex, bridge membership, cumulative errors/drops,
  bound listeners and IPv4/IPv6 routes with explicit missing-access semantics.
- Read structured Linux journal priorities and service identity; wrap full messages, avoid folding
  unrelated sources together, and retain successful collector access notices as coverage limits.
- Use spare cockpit height for per-workload CPU history charts and live inventory detail panels.
- Show a bounded workload overview with named VMs, grouped services and host RAM, swap,
  storage and temperature context on larger terminals; keep the full process list in lens-top.
- Inspect local libvirt VMs read-only, including stable UUID identity, CPU, host RSS,
  network and disk counters, allocations and live charts.
- Show inventory age and collection coverage limits, with informational health findings
  explaining unavailable data instead of claiming the entire host is clear.

## [0.3.6] - 2026-10-29

### Added

- Support local LXD containers and virtual machines, including resource allocations and lifecycle
  actions, alongside Docker, Podman and nerdctl.
- Show live per-instance CPU, memory, network and disk activity with automatic container sampling.

### Fixed

- Let cockpit CPU and network histories fill the available chart width and scroll only at
  the viewport edge; calculate peaks from visible samples.
- Refresh cockpit summaries and specialist inventories automatically in the background,
  retaining the last complete cockpit inventory while collecting its replacement.
- Ignore carrier-down bridges with no attached ports unless they carry the default route.

## [0.3.5] - 2026-09-17

### Added

- Add a focused, read-only AI and accelerator diagnostic view backed by the Dataplicity agent's
  authoritative state, including accelerator, model-store, runtime, input, fallback and error
  evidence with explicit unavailable and stale reasons.
- Add AI Fleet handoff selectors for model, runtime, accelerator and input source investigations.

## [0.3.4] - 2026-09-06

### Fixed

- Release tag `v0.3.4` republishes the nerdctl container inventory from #81 (`v0.3.3` tag was not reachable from `main` and could not be moved).

## [0.3.3] - 2026-09-06

### Added

- `lens-containers` inventories **nerdctl** the same way as Docker and Podman (Dataplicity OS Softwares).

## [0.3.2] - 2026-09-01

### Changed

- `lens-top` fills a large screen instead of stretching the process name across it: the name column
  is capped, the width it leaves over goes to a new `COMMAND` column showing the command line, and
  the popups stop growing once their text fits.
- `lens-top` adds a `HOST` panel with uptime, core count and swap beside the charts on a wide
  terminal, and only adds a column group while the process name still reads comfortably beside it,
  so names are no longer cut to a few characters just after the I/O columns appear.
- A `lens-top` chart stops at the width its history can draw instead of trailing off into blank
  columns. The history stays a fixed span of time on every terminal size.

## [0.3.1] - 2026-08-31

### Added

- Suite-wide scripting depth: `--jsonl`, `--fields`, `--quiet`, `--match`, domain selectors, and
  opt-in assertion flags (`--fail-if-*`, `--expect-count*`, `--fail-on*`) with exit status `3`.
- Safer scripted actions: unique-match resolution for `lens-top --signal` and
  `lens-services --action`, plus `--expect-name`, `--expect-active`, and `--wait`.
- `lens-containers` specialist for Docker/Podman inventory (`runtime`, `id`, `name`, `image`,
  `status`, `state`, `created`, `ports`) with silent hide when runtimes are absent/not live,
  permission warnings when the socket/group blocks access, and safe `start` / `stop` / `restart`
  actions.
- ASCII drawing fallback for terminals that cannot display Unicode, detected from `TERM` and the
  locale, with `--ascii` / `--unicode` per command and `LENS_ASCII` for a shell. The cockpit passes
  its conclusion to the specialists it launches.
- `Ctrl+L` redraws the screen in every interactive view.

### Changed

- Interactive views on a virtual or serial console draw a complete frame every second, so kernel log
  output printed over a frame no longer stays on screen.

- Homebrew install docs require `brew trust` for the third-party formula, matching `dataplicity-cli`.
- The Homebrew tap formula now installs macOS archives directly from Lens GitHub Releases instead of
  mirroring them onto the tap release.
- Exit-status contract documents status `3` for assertion / expect policy failures.

## [0.3.0] - 2026-08-06

### Added

- The 1.x platform/support policy and a threat model covering local data, actions, hostile input,
  privilege boundaries and release provenance.
- Operator documentation for platform compatibility, the command-line and exit-status contract,
  structured-output fields, package verification and upgrades, and practical troubleshooting.
- Shared Linux process, history, diagnostics, terminal UI and output architecture.
- A production-safe `lens-top` process explorer with TUI, plain, JSON and JSON Lines output.
- Deterministic demo mode, fixture tests, packaging and release automation.
- The `lens` cockpit plus service, log, disk, network and health specialist binaries.
- Schema-version-2 system entities and cross-domain relationships.
- Complete-suite GNU/musl archives, Debian/RPM packaging and Pages documentation.
- Raspberry Pi OS packages for 64-bit and 32-bit Raspberry Pi systems.
- Responsive diagnostic shell overlays that keep live system data visible while local commands run.
- Local clock information throughout the interactive suite.
- Guarded interactive process signals and systemd service actions with pinned targets, explicit
  review, confirmation and post-action verification.
- A `lens-system` view for clock/NTP state, resolver configuration, local accounts and groups, and
  public certificate files visible to the invoking user.
- A `lens-hardware` view for device identity, firmware, Linux thermal/hwmon sensors, Raspberry Pi
  power and throttling status, and USB/serial inventory on Linux and macOS.
- Live RX/TX rate charts in `lens-net`, with per-interface activity and responsive compact output.
- Native Apple Silicon and Intel release archives plus the same release-triggered, checksummed and
  protected Homebrew tap PR flow used by `dataplicity-cli`.

### Changed

- Security and repository settings docs no longer describe an internal-only repository, ready for
  the public open-source release.
- Interactive commands now choose contrasting colours for light and dark terminal backgrounds, with
  explicit `--theme` and `LENS_THEME` overrides for terminals that do not report their background.
- Primary text now follows the terminal's own foreground and automatic accent colours retain
  contrast when browser terminals omit their light-background metadata.
- Cockpit and specialist frames now overwrite in place before clearing trailing cells; static views
  avoid one-second clock repaints that caused flashing on slower remote terminals.
- Browser terminals receive the contrast-tested RGB palette even when they omit colour capability
  metadata, and every interactive command explicitly clears and resets the terminal on exit.
- Cockpit log summaries report flagged errors and warnings instead of a capped row count. System
  summaries report clock, DNS and login context instead of capped certificate totals.
- System detail focuses on login-capable identities and locally managed certificates, with subject,
  issuer, expiry and path metadata where OpenSSL is available; bulk root CA catalogues are omitted.
- System context is split into visible Clock/NTP, DNS, Users, Groups and Certificates sections;
  Tab, Shift+Tab and keys 1–5 jump directly between them.
- `--once` now produces a plain snapshot consistently across the cockpit and every specialist;
  irrelevant specialist flags fail clearly, visible log fields participate in filtering, and an
  explicit `lens-top --interval` is honoured for one-shot measurement.
- Anchored cockpit and specialist footers clear rows vacated by shorter detail screens, preventing
  list content from remaining underneath storage, log and other drill-down views.
- Direct Rust dependencies are updated to their current Rust-1.88-compatible releases.
- Terminal refreshes are emitted as synchronized frames, process views respect the terminal's own
  background colour, and the fixed-width updating badge no longer shifts the header.
- Linux network collection falls back to sysfs and procfs when minimal containers do not include
  `iproute2`; storage health findings open the affected mount directly.
- Every command page now documents operational workflows, screen fields, controls, filters, action
  safety, platform differences and incomplete-data semantics; a cross-tool operations guide connects
  the views into practical fault-finding sequences.
- The `lens` cockpit now opens with useful host and process status while slower service, log,
  storage and network checks continue in the background.
- Interactive specialist screens now open immediately with a loading state and collect only the
  selected domain; opening Storage no longer waits for unrelated log, service and network scans.
- Logs now opens as a navigable list with message details. On macOS it shows the latest minute
  first, then loads the previous hour in the background without moving the selected message.
- Health findings can now be selected and opened to review their evidence and suggested checks;
  common service and storage findings appear while the remaining checks continue.
- Storage and Network publish their primary data before slower device, open-file and listener
  probes finish.
- Documentation navigation groups the specialist commands under the suite instead of promoting one
  command on its own.
- Search now opens as a modal card instead of replacing the specialist screen.
- Process lists keep the selected row centred when possible, including after reaching the last row.
- Storage summaries name the root filesystem clearly, and every specialist uses the same host-name
  discovery path on macOS.
- User documentation now leads with installation and live collection; deterministic sample data is
  kept in contributor documentation.
- Pull requests no longer repeat complete release-bundle assembly after the parallel CI builds.
- Cockpit log summaries now distinguish collection failure from a genuine zero-entry result.
- Wide storage detail views use paired fields instead of leaving most of the terminal empty.
- Installation guidance now starts with Raspberry Pi OS and Debian packages, with macOS as a
  supported secondary path.
- User documentation now describes shipped behavior only; roadmap and unimplemented-feature copy
  has been removed from the product site.
- Debian and RPM packages now use statically linked binaries so Raspberry Pi OS and Debian installs
  do not inherit the build runner's glibc version.
- System-section navigation keeps rows above and below the selection visible when the cursor crosses
  a section boundary instead of jumping the selected row to the top of the terminal.

## [0.2.0] - unreleased

Lens suite MVP release target.

## [0.1.0] - unreleased

Initial release target.
