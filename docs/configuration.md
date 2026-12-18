# Configuration

## Scope

This document is the schema reference for every file launchpi reads, and the
contract behind the copy-TOML buttons in the web UI.

The goal stated in `plan.md` is that configuration made in the web UI can be
saved as a config file, and that the config file can be declarative. This is
what makes that true: what the daemon writes, what the UI copies, and what a
Nix generator would produce are the same documents.

## Locations

| Path | Contents |
| --- | --- |
| `$LAUNCHPI_CONFIG_DIR`, else `$XDG_CONFIG_HOME/launchpi`, else `~/.config/launchpi` | configuration |
| `$LAUNCHPI_STATE_DIR`, else `$XDG_STATE_HOME/launchpi`, else `~/.local/state/launchpi` | volatile runtime state |
| `$XDG_CACHE_HOME/launchpi`, else `~/.cache/launchpi` | decoded and fetched assets |

```text
~/.config/launchpi/
  devices.toml
  panels.toml
  values.toml
  plugins/
    http.weather.toml
    mpris.default.toml
    hass.home.toml
```

State and cache are both reconstructible. `runtime.sqlite3` holds only the last
known connection status per surface, and the asset cache is content-addressed.
Deleting either costs nothing but a reconnect and a re-fetch. Configuration is
the only directory worth backing up or checking in.

`ids/` in the state directory holds the last number each kind of id has handed out, so a deleted panel's id is not handed out again.
Deleting it only lets the daemon count again from the ids that exist.

Writes are atomic: the daemon writes `<name>.toml.tmp` and renames.

## Fonts

Launchpi bundles DejaVu Sans and its licence and registers the font before rendering.
Text without a `font_family` uses DejaVu Sans, including on a host with no installed fonts.
A panel can set `font_family` as its default, and a text layer can override the panel family.
Other families must be installed on the host.
The daemon embeds the font and writes it under `fonts/DejaVuSans.ttf` in its cache directory before registration.
A copied binary does not need its source checkout.
If caching or registration fails, the daemon logs a warning and continues with the host fonts.
The Nix package installs the font licence with the daemon.

```toml
[[panels]]
font_family = "Inter"

[[panels.controls.default_state.layers]]
kind = "text"
text = "Kitchen"
font_family = "JetBrains Mono"
size_role = "label"
```

On NixOS, install font packages and enable Fontconfig with
`fonts.fontconfig.enable = true`.

A text layer can select `size_role = "caption"` for 14 px, `"label"` for 18 px, `"value"` for 24 px, or `"auto"` to fit the available space.
Omitting `size_role` keeps automatic fitting.
An explicit `font_size` overrides every size role, including `auto`.
The web editor exposes both the named size and the pixel size override.
The NixOS layer module accepts the same `size_role` values, with `null` keeping automatic fitting.
`GET /api/fonts` includes the bundled family.

## devices.toml

Physical hardware endpoints. Each device declares its layout and capabilities
and may select one compatible active panel.

```toml
version = 2

[[devices]]
surface_id = "stream-deck-studio-2"
name = "Stream Deck Studio 025912._elg._tcp.local."
host = "10.0.0.195"
port = 5343
serial_number = "A9IJA541301ZUS"
model = "Stream Deck Studio"
active_panel_id = "panel-1"
brightness = 65
is_enabled = true

[devices.layout.Grid]
columns = 16
rows = 2

[devices.capabilities]
supports_color = true
supports_images = true
supports_text = true
supports_brightness = true
supports_haptics = false
```

| Field | Type | Notes |
| --- | --- | --- |
| `surface_id` | string | Stable identity; referenced by nothing else, but changing it orphans the device's runtime status row. |
| `name` | string | Display name. Launchpi uses the mDNS service name for network discovery and the model and serial number for USB discovery. |
| `connection_kind` | `network` or `usb` | Defaults to `network` for existing configurations. |
| `host`, `port` | string, integer | Required for network devices. Omit both for USB devices. NixOS defaults the network port to `5343`. |
| `serial_number` | string | Required for USB devices and optional for network devices. Launchpi uses it to find the same USB device after unplugging it. |
| `model` | string | Matched against known model names to pick layout and quirks, such as the Stream Deck XL image flip. An unknown name is reported and gets no layout of its own. |
| `layout` | enum | `[devices.layout.Grid]` with `columns` and `rows`, or `layout = "Freeform"` for keyless surfaces such as the Network Dock. |
| `capabilities` | table | Gates which panels may be assigned. |
| `active_panel_id` | string, optional | Must name a panel whose layout and capabilities are compatible, otherwise the device stays unassigned. Without it, the first compatible panel in `panels.toml` is assigned at start. Under a read-only declarative configuration a panel picked in the web UI is not written back, so it lasts until the daemon restarts. |
| `brightness` | integer | Preferred awake backlight brightness from `0` through `100`. Defaults to `100`. Manual display-off state is runtime-only. |
| `is_enabled` | boolean | A disabled device is not connected to. |

Launchpi reads versions 1 to 3.
It writes version 2 for network-only configuration and version 3 when it stores a USB device.
It discovers the Stream Deck XL, Original V2 and Mk.2 at startup and when you plug them in, without a manual entry.
The USB device keeps its `surface_id` and panel assignment when it reconnects, even if Linux gives it a different `hidraw` node.
USB discovery does not depend on `LAUNCHPI_DISCOVERY`, which controls mDNS only.

The NixOS module grants the service group read and write access to supported Stream Deck `hidraw` nodes.
On other Linux installations, the daemon's user needs equivalent access.

Launchpi also finds the Launchpad Mini Mk2 and the Launchpad Mini Mk3 over MIDI at startup and within two seconds of plugging one in.
A Launchpad reports no serial number, so its model name is stored as `serial_number`, and the daemon drives one Launchpad of each model.
Every button is a key on a 9 by 9 grid, with key index `row * 9 + column`; the top-right cell is the logo and has no key.
A key lights in the colour of its first `fill` layer that resolves, and text, images and borders do not show.
Launchpads are reached through the MIDI backend the daemon was built with, see [MIDI backend](#midi-backend).

Connection status and last error are runtime state and never appear here.
Network Dock children are enumerated from the dock at connect time and are not
persisted either; adding one by hand has no effect. A child's preferred
brightness is stored on its Network Dock parent and inherited when the child is
enumerated again.

## MIDI backend

The daemon talks MIDI through one backend, chosen when it is built, because midir compiles one backend per build.

| Backend | Build | Needs at runtime |
| --- | --- | --- |
| ALSA sequencer (default) | `cargo build`, or the Nix package as is | Read and write access to `/dev/snd/seq`, which the `audio` group has on most distributions. The NixOS module adds the service user to `audio`. |
| JACK | `cargo build --features jack`, or `launchpi.override { withJack = true; }` | A JACK server the daemon's user can reach, with the Launchpad's MIDI ports in its graph: PipeWire's JACK bridge, or `jackd` with `a2jmidid -e`. midir does not start a server. Under the NixOS module the service runs as `launchpi`, so a desktop user's session server is not reachable unless it is shared with that user. |

## panels.toml

Reusable virtual control grids. A panel is not bound to a device; a device
selects a panel.

```toml
version = 2

[[panels]]
panel_id = "panel-1"
name = "Home"
dial_ring_levels = [24, 67]

[panels.layout]
columns = 16
rows = 2

[panels.capabilities]
supports_color = true
supports_images = true
supports_text = true
supports_brightness = true
supports_haptics = false

[[panels.controls]]
control_id = "play"
name = "Play"

[panels.controls.position]
column = 0
row = 0

[panels.controls.default_state]
text = "$(mpris.default:title)"
image = "$(mpris.default:art)"
is_pressed = false

[panels.controls.default_state.foreground_color]
red = 255
green = 255
blue = 255
alpha = 255
```

`version` is `2` as of the plugin system. The loader accepts `1` and `2`, and
always writes `2`.

### Control

| Field | Type | Notes |
| --- | --- | --- |
| `control_id` | string | Unique within the panel. |
| `name` | string | Editor label only; never rendered. |
| `position` | table | `column` and `row`, both zero-based. Two controls may not share a cell, and a control outside the layout is a validation error. |
| `default_state` | table | See below. |
| `pressed_state` | table, optional | Drawn as written while the key is held, an empty one included. When absent, the held key is its `default_state` darkened by a translucent black layer, with a light frame inside its edge; the label and icon stay. Release returns to whatever `default_state` resolves to at that moment. |
| `action_bindings` | array | What the control does. |

The key index sent to hardware is `row * columns + column`.

### Rendered state

| Field | Type | Notes |
| --- | --- | --- |
| `text` | string, optional | Interpolated: `$(instance:variable)`, with `$$` for a literal dollar. |
| `image` | string, optional | An `AssetId`, or a `$(...)` reference that resolves to one. |
| `overlay_image` | table, optional | A badge drawn small in a corner and never dimmed by the label scrim. `image` is an `AssetId` or a `$(...)` reference; `anchor` is one of the nine positions, default `bottom_end`; `scale_percent` is its size as a share of the key, default `32`. |
| `foreground_color`, `background_color` | table or string, optional | A table of `red`, `green`, `blue`, `alpha` is a fixed colour. A `"$(...)"` string binds the colour to a value, so a key can take a light's real colour. |
| `border` | table, optional | `color` takes the same forms as the colours above; `width` is the inset frame's depth in pixels, default `5`. A `color` that does not resolve draws no frame. |
| `progress` | table, optional | `value` and `maximum_value`; drawn as a bar along the bottom edge. |
| `is_pressed` | boolean | Present on `default_state` and `pressed_state` for symmetry; the daemon does not read it. |

`AssetId` takes one of three forms:

```text
builtin:<shape>     circle, diamond, pause, play, square, triangle
file:<path>         a path on disk
hash:<sha256>       an entry in the asset cache, published by a plugin
```

### Action bindings

```toml
[[panels.controls.action_bindings]]
gesture = "press"

[[panels.controls.action_bindings.actions]]
type = "invoke_integration"
integration_id = "hass.home"
action_name = "light.toggle"
parameters = { entity_id = "light.kitchen" }

[[panels.controls.action_bindings.actions]]
type = "wait"
duration_ms = 200

[[panels.controls.action_bindings.actions]]
type = "change_panel"
panel_id = "panel-2"
```

`panel_id` names another panel in `panels.toml`.
The id is an opaque string, so a panel written by an older version keeps working under its old id, such as `studio-panel-1`.

`gesture` is one of `press`, `release`, `hold`, `rotate_clockwise`,
`rotate_counter_clockwise`, `value_changed`. `hold` carries a duration:

```toml
gesture = { hold = { duration_ms = 800 } }
```

Actions within a binding run in order, and `wait` genuinely pauses the chain.
A failing action logs and the chain continues.

| Action `type` | Fields |
| --- | --- |
| `invoke_integration` | `integration_id`, `action_name`, `parameters` |
| `set_variable` | `variable_name`, `value`. Unqualified names land in the `user` namespace, readable as `$(user:name)`. |
| `change_panel` | `panel_id` |
| `set_surface_display` | `surface_ids`, `include_triggering_surface`, `is_display_off` |
| `set_surface_brightness` | `surface_ids`, `include_triggering_surface`, `brightness` from `0` through `100` |
| `wait` | `duration_ms` |

`surface_ids` may name direct Stream Decks or stable Network Dock parents. A
dock target resolves to its attached Stream Deck at runtime. The daemon rejects
the whole operation before changing any display if one target does not support
display control. Launchpad and other MIDI surfaces never support these actions.

### Binding a field to a value

Any of `text`, `image`, `overlay_image.image`, `foreground_color`,
`background_color` and `border.color` may hold a `$(instance:value)` reference
instead of a literal. The control repaints
whenever the referenced value changes.

```toml
[panels.controls.default_state]
text             = "$(mpris.default:title)"
background_color = "$(hass.home:light.kitchen.color)"

[panels.controls.default_state.foreground_color]
red = 255
green = 255
blue = 255
alpha = 255
```

A colour reference resolves through the value's rendered text, so a plugin may
publish either a structured colour or a `#rrggbb` string. `#rgb` and `#rrggbbaa`
are accepted too. A reference that resolves to something unparseable leaves the
colour unset rather than painting the key black, so a plugin that has not
answered yet looks unstyled rather than broken.

There is no separate feedback concept. An earlier draft had plugins declare
boolean queries that overlaid a style; binding the field directly does the same
job and can also carry a colour, which a boolean never could.

## Configuration problems

A wrong entry never stops the daemon.
A file it cannot read at all does: a TOML syntax error or an unsupported `version`. The daemon logs the file and the reason and exits.
The daemon leaves out what it cannot use, logs each problem at warn level, and lists it under `config.problems` in `GET /api/devices`.
The web UI shows the list in the sidebar, and on the page of the device or panel it is about.
Each problem has a `kind`, the `source` file and entry, a `message` and an `outcome`, which says what the daemon did instead.
The list is worked out from the files and the devices and panels as they are now, so a problem ends the moment it is no longer true.
Under a read-only declarative configuration the files are generated, so `source` points at `services.launchpi.settings` instead of the file.

| `kind` | Cause | Outcome |
| --- | --- | --- |
| `duplicate_panel_id` | Two panels in `panels.toml` share a `panel_id`. | The first is kept. The later one is skipped before it is checked, so a broken later row does not stop the daemon. |
| `duplicate_surface_id` | Two devices share a `surface_id`. | The first is kept. The later one is skipped before it is checked. |
| `duplicate_endpoint` | Two devices share `host` and `port`, or the `serial_number` of a USB deck. | The first is kept. The later one is skipped before it is checked. |
| `invalid_panel` | A panel row is valid TOML but cannot be used, for example it has no name or a layout of zero columns. | The row is skipped and stays in the file. The other panels load. |
| `invalid_device` | A device row is valid TOML but cannot be used, for example a brightness above `100` or a USB device with a host. | The row is skipped and stays in the file. The other devices load. |
| `unknown_model` | A device names a `model` this daemon does not know. | Without a `layout` in the entry, the device is `Freeform` with no capabilities and shows no panel. With one, the layout stays and the device has no model dials. A USB deck takes the model its hardware reports when it is plugged in. |
| `missing_panel` | `active_panel_id` names no panel, in the file or after a panel is deleted while the daemon runs. | The device has no panel. It takes the panel as soon as one with that id exists and fits. |
| `panel_does_not_fit` | `active_panel_id` names a panel with another layout, or one that needs capabilities the device lacks. | The device has no panel. It takes the panel as soon as it fits. |
| `unknown_reference` | A key on a device shows `$(instance:name)` and no plugin instance is called `instance`, or the plugin has no value called `name`. A plugin that has not answered yet is not a problem. | The key draws the value as empty. |
| `invalid_colour` | A colour value on a key resolves to text that is not a colour, such as `burgundy`. A value that is not published yet is not a problem. | Text and bars use white, and other layers are left unstyled. |
| `saves_refused` | `devices.toml` or `panels.toml` has skipped entries. | Saves are refused until the file is fixed and the daemon is restarted. |

A file with skipped entries is never rewritten, because the rewrite would delete them.
While one exists, every request that saves, on a device or a panel or `POST /api/config`, is refused with `409` and nothing is changed or written.
Each blocked file is listed as a `saves_refused` problem.
Fix the file and restart.
A panel a device asked for that is missing or does not fit is not skipped, and a save writes it back as the entry had it.
A read-only declarative configuration never writes, so it never refuses.

A device added through `POST /api/devices` or from discovery goes through the same rule as one in `devices.toml`.
A deck some device already holds answers `409` with the device that was kept. A `model` the daemon does not know answers `400`, and `POST /api/devices` takes no `model` field.

## values.toml

Values you define yourself, as opposed to ones a plugin publishes. They live in
the `user` namespace, are seeded at boot, and are what `Action::SetVariable`
writes to.

```toml
version = 1

[[values]]
name = "scene"
value = "evening"
description = "Which lighting scene the panels assume"
```

`value` may be a string, a number or a boolean; its TOML type decides the value
kind. Read it back as `$(user:scene)`.

These are the only values worth persisting — everything else is re-derived from
its source when an instance starts.

## plugins/

One file per plugin instance. The filename is the identity: `<type>.<name>.toml`
becomes the `integration_id` `<type>.<name>`, where `name` matches
`[a-z0-9][a-z0-9-]*`. There is no index file — the directory listing is the
instance list, so adding an instance declaratively is adding a file.

A file whose `<type>` is not compiled into the daemon loads as an instance in
the error state and is shown in the UI with the reason. It does not stop the
daemon from starting.

```toml
# plugins/http.weather.toml
version = 1
enabled = true
display_name = "Weather"

[config]
base_url = "https://api.open-meteo.com"
timeout_ms = 5000
authorization = { env = "LAUNCHPI_WEATHER_KEY" }

[[config.poll]]
name = "temperature"
path = "/v1/forecast?latitude=52.37&longitude=4.89&current=temperature_2m"
interval_ms = 60000
extract = "current.temperature_2m"
```

| Field | Type | Notes |
| --- | --- | --- |
| `version` | integer | Instance file schema version, currently `1`. |
| `enabled` | boolean | A disabled instance is not started. Its bindings resolve to nothing rather than to an error. |
| `display_name` | string, optional | UI label. Defaults to the instance id. |
| `config` | table | Shape is defined by the plugin's manifest and validated at start. |

The keys under `[config]` are plugin-specific; each plugin's manifest declares
them, which is also what generates its form in the web UI. See the per-plugin
sections in `plugin-authoring.md`.

## Secrets

Any configuration field a plugin declares as a secret accepts three forms:

```toml
token = { env = "LAUNCHPI_HASS_TOKEN" }   # read from the environment at start
token = { file = "/run/agenix/hass-token" }  # read from disk at start, trimmed
token = "eyJhbGciOi..."                    # inline
```

Resolution happens once, when the instance starts. A missing variable or an
unreadable file puts that instance into the error state with a readable message;
it never panics and never starts the plugin with an empty credential.

Instance files are written with mode `0600` because the inline form is
permitted. Prefer `env` or `file` on any machine where the config directory is
not private.

**Exports never contain an inline secret.** Every copy-TOML and config export
path replaces an inline value with a reference placeholder:

```toml
token = { env = "LAUNCHPI_HASS_HOME_TOKEN" }
```

The placeholder name is derived from the instance id and the field name, so the
exported document is not merely redacted — it is directly usable, given the
environment variable. That is the property that makes a copy-TOML button safe to
press on a machine whose config is about to be pasted into a repository.

The web UI edits which form a secret reference takes. It never displays a stored
inline value back to the browser.

## Copy TOML and declarative use

Every export endpoint emits a document in the same schema the daemon loads, not
a separate export format. A copied panel is a one-panel `panels.toml`; a copied
device is a one-device `devices.toml`; a copied plugin instance is that
instance's file.

| Source | Endpoint | Emits |
| --- | --- | --- |
| Panel editor | `GET /api/panels/:panel_id/config` | one-panel `panels.toml` |
| Device detail | `GET /api/devices/:surface_id/config` | one-device `devices.toml` |
| Plugin instance | `GET /api/plugins/:integration_id/config` | one instance file |
| Whole config | `GET /api/config/export` | every file, separated by path comments |

Two consequences worth stating. Concatenating two copied panels under a single
`version` header is a valid `panels.toml`, because the schema is a list.
And round-tripping is exact apart from secrets: pasting an export into a fresh
`LAUNCHPI_CONFIG_DIR` reproduces the same state.

For a declarative setup, generate these files into the config directory and set
`LAUNCHPI_CONFIG_DIR` to point at them. Runtime state and the asset cache stay
outside it and need no special handling. Note that the daemon writes to the
config directory whenever the UI mutates something, so a read-only or
store-managed config directory makes the UI's save paths fail — that is the
intended trade for determinism, but it should be a deliberate choice rather than
a surprise.

## References

- `plugins.md` for the plugin system design
- `plugin-authoring.md` for adding a plugin type
- [XDG Base Directory Specification](https://specifications.freedesktop.org/basedir-spec/latest/)
