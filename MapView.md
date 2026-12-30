# Map Builder — design and handover

Status: **built and in beta.** The step notes further down say what each step did and what is still open.
Read `CLAUDE.md` first: its rules (engine separate from UI, `ui.rs` for shared widgets, tolerant settings, atomic saves, tests named as statements, `--locked`, clippy `-D warnings`, no shell strings, windows-sys behind safe functions) all apply.

## Goal

A **Map Builder** button opens a diagram of the network, drawn as a spider/tree. It works on **any network** with no special hardware. Nothing about the topology can be discovered reliably (unmanaged switches are invisible), so the user **untangles the network by hand**, and the app **remembers** it.

1. Open Map Builder. Every discovered device starts in **Uncategorised**.
2. The user moves each device under a **switch**, **access point (AP)** or the **router**.
3. The user can add **switches/APs** with a custom name (they have no MAC address, they exist only on the map).
4. Everything is saved. Next time the map opens exactly as left.
5. A **new** device that appears later goes to Uncategorised and is highlighted as new.

Later layers on the same map (the format below already has room for them, so adding them needs no file migration): **VLANs**, **live ping status**, **focus on one switch's subtree**, filters, export.

## Design principles (do not break these)

1. **The map is a tree of nodes.** Router at the root, hubs (switch/AP) and devices below. Anything beyond a tree (redundant uplinks) is allowed in the file but not drawn in v1.
2. **Stored = user decisions. Runtime = facts about now.** The file holds names, parents, VLAN labels, flags. It never holds ping results, current IPs of discovered devices, online/offline, or filter state. Those are recomputed.
3. **Derived values are never saved.** A suggested VLAN (from the subnet), a "suspect switch", a count of devices up: all computed on demand.
4. **Every user change is a `MapEdit` command** applied by the engine (move, rename, add hub, delete, merge, set flag...). This gives undo/redo, tests without a window, and one place that enforces rules (no cycles).
5. **Layout does not depend on status or filters.** Pings and filters recolour or dim nodes. They never move them, or the map would jump while the user watches it.
6. **Unknown fields survive a save.** An older app version must not delete fields written by a newer one.
7. **Privacy.** The map file holds MACs and device names. It stays on the PC, never in the repo, never in published screenshots (invented devices only).

## Concepts

| Term | Meaning |
|---|---|
| Site | One map. Usually one physical network, which may contain several subnets/VLANs. Has a name and a list of things it matches (see Identity). |
| Node | Anything on the map. Kinds: `Router`, `Hub` (switch/AP/hub/other), `Device`. |
| Device | A discovered host (id from its MAC), or a **manual device** the user typed in (name + IP, no MAC). |
| Uplink | A node's link to its parent: parent id plus link details (medium, port, speed, tagged VLANs). |
| Uncategorised | Nodes with no uplink. Shown in a side tray, not in the tree. |
| Mobile / Fixed | Per-node flag. Mobile nodes are drawn with a dashed link. |
| VLAN | A labelled number (1..4094) with a name, a colour and optionally a subnet. Stored per site. |
| Status | Live ping result for a node. Runtime only. |
| Focus | A view state: show only one hub and everything below it. Runtime only. |

## Data model

Engine code, no UI types. Module `map.rs` (`//! ` line first). Storage, layout and ping live in separate modules.

```text
Site {
    version: u32,               // starts at 1; load older versions tolerantly
    name: String,
    match_: Vec<String>,        // gateway MACs / subnets that select this site
    vlans: Vec<Vlan>,
    nodes: Vec<Node>,
    extra: Map<String, Value>,  // unknown top-level fields, written back unchanged
}

Vlan {
    id: u16,                    // 1..=4094
    name: String,
    colour: u8,                 // index into a theme palette, not an RGB value
    subnet: Option<String>,     // CIDR, used only to SUGGEST membership
}

Node {
    id: NodeId,                 // see ids below, never reused
    kind: Kind,                 // router | switch | ap | hub | other | device
    name: Option<String>,       // user text; validated (length, no control chars)
    label_cache: Option<String>,// last display name seen, for showing an unseen device; never shown over live data
    mac: Option<String>,        // normalised; None for hubs and manual devices
    address: Option<String>,    // MANUAL IP/host only (hub management IP, manual device). Discovered IPs are runtime.
    uplinks: Vec<Uplink>,       // empty = Uncategorised (or the Router, the root). v1 uses and draws index 0 only.
    vlan: Option<u16>,          // untagged/access VLAN of this node's port. None = not stated (NOT "VLAN 1").
    mobile: bool,
    ping: PingMode,             // Auto | Always | Never
    tags: Vec<String>,
    note: Option<String>,
    collapsed: bool,            // hubs only
    pos: Option<(f32, f32)>,    // only if the user dragged it
    alias_of: Option<NodeId>,   // merge: this MAC belongs to the same device as another node
    extra: Map<String, Value>,
}

Uplink {
    parent: NodeId,
    medium: Wired | Wifi | Fibre | Powerline | Other,
    port: Option<String>,       // free text, e.g. "port 5"
    speed_mbps: Option<u32>,
    vlans: Vec<u16>,            // TAGGED VLANs this link carries (trunk). Informational.
    ssid: Option<String>,       // Wi-Fi only
}

HubKind = Switch | AccessPoint | Hub | Other
```

Node ids (a string, so the file stays readable):

- `router`: the single root of the site.
- `mac:aa-bb-cc-dd-ee-ff`: a discovered device. Lowercase, `-` separated like the rest of the app; `AA:BB:..` in any case is accepted and turned into this by one function, `normalise_mac`.
- `hub:<8 hex>`: a user-made switch/AP. Generated once.
- `man:<8 hex>`: a manual device with no MAC (for example a device in another VLAN that the scan cannot see).

Rules the engine must enforce (in `MapEdit`, with tests):

- **No cycles.** A hub cannot be moved under itself or its own descendants. Check before applying.
- **Exactly one `router`.** It cannot get an uplink and cannot be deleted.
- **Only a hub or the router can be a parent.** A device cannot have children.
- **Deleting a hub** sends its children to Uncategorised (or to the deleted hub's parent, user's choice). Never silently drop nodes.
- **A node seen in the scan but absent from the file** is Uncategorised. It is not written to disk until the user acts on it, so the file holds decisions, not a copy of the scan.
- **A node in the file but not currently seen** stays on the map, greyed. A "forget" action removes it.
- **VLAN ids** outside 1..=4094 are rejected. Deleting a VLAN clears it from nodes after confirmation.

## Sites and networks

Decided. A **site** is one place the PC connects to, with its own map. It belongs to the whole app, not only Map Builder: the device list, the map, new-device marks and alerts follow the same current site.

**Identifying the network.** The router's MAC address is the main clue and the IP network (`192.168.1.0/24`) backs it up. A site lists both in `match`.

| Found | Result |
|---|---|
| Router MAC is listed by one site | That site, without asking |
| Listed by several | The one that also lists the IP network, else ask |
| A shared failover MAC (VRRP, HSRP) | That site only if the IP network matches too |
| Only the IP network matches (router replaced, no MAC to read) | Ask "Is this Home?" |
| A map that lists nothing yet (saved before sites) | Ask |
| Nothing matches | A new site, named after the IP network until renamed |

**Rules.**

- **Never merge on a weak match.** The same IP range alone proves nothing. Asking never stops the scan.
- **Easy by default.** Known networks switch on their own; unknown ones need no popup.
- **Each scan and map is locked to its site.** When the network changes, the open map changes with it and never saves into another site.
- **Wait for the router's MAC** before choosing; a slow router is not an unknown network.
- **One name everywhere.** The site name is the network's name in the whole app: it is shown and renamed where the adapter is picked, and the map title is the same name.
- **Visible and reversible:** the site name is shown, with switch, rename, merge and "All sites".
- **New means new to this site.** The first scan of a site flags nothing.
- Wi-Fi names may need location permission on newer Windows, so they are not relied on.

**Build order.**

1. `feature/map/sites`: identify the network and open the matching map (done in this step).
2. Switch, rename and "use this map for this network" (done). Merging two maps is left.
3. Devices remember the networks they were seen on; the list and map show the current site, with "All networks"; new-device marks, offline alerts and conflict checks are per network (done). A list saved before this joins the first network found.

## Identity and site

- Discovered device key = normalised MAC.
- **A map belongs to a site, not to a single subnet.** With VLANs one building has several subnets, and the scanner only sees its own. A site lists what selects it in `match_` (gateway MACs, subnets). Which site is picked is set out in Sites and networks above. A laptop on a café network must not inherit the home map.
- Files: `maps/<site-file>.json` beside the settings file. The file name is generated or sanitised, never built from raw user text (paths are checked).
- **Random MACs** (locally administered bit set: second hex digit of the first byte is 2, 6, A or E) change per network or after a reset, so such a phone looks new. v1 offers a manual **Merge into…** (`alias_of`) and a hint on those devices. No automatic guessing.
- One physical device may have several MACs (Wi-Fi + Ethernet). `alias_of` covers that too.
- IP addresses change (DHCP). The MAC is the identity, the IP is runtime.

## Storage

- JSON, hand-editable, reloads live like the settings file.
- **Read tolerantly:** unknown fields kept in `extra`, damaged nodes skipped (not fatal), older `version` values still load.
- **Write:** to a temporary file, then rename. If the file changed on disk since it was read, reload and merge first (do not overwrite outside edits).
- Limit file size and node count when reading, so a bad file cannot exhaust memory.
- Do not rewrite the file on every scan. Write only after a user edit.

## Runtime overlays (never stored)

```text
Discovered { by id: ip, hostname, vendor, last seen }   // from the existing scanner/index
Status     { by id: state, rtt, loss, history }          // from the ping engine
View       { focus root, filters, selection, zoom }      // UI state
```

The view is `merge(Site, Discovered)` plus overlays. The same merged model feeds the diagram, the outline view, the CLI and the MCP server.

## VLANs

What a VLAN is in this model, and what it is not:

- A VLAN belongs to the **port a node is plugged into**, not to the tree shape. Two devices on one switch can be in different VLANs. So `Node.vlan` describes the node's own (untagged/access) port, and `Uplink.vlans` lists the **tagged** VLANs a trunk between two hubs carries.
- `vlan: None` means "not stated". Never treat it as VLAN 1. Never inherit a VLAN from the parent silently: a switch can serve several VLANs.
- A VLAN is defined once per site (`Site.vlans`: id, name, colour index, optional subnet).
- The router is the root for every VLAN (router-on-a-stick or L3 switch). The tree does not change; VLANs overlay it.

**What the scanner can and cannot see.** A scan sees only the subnet of the PC it runs on. Devices in other VLANs are invisible to ARP, and appear at most by IP through routing, with no MAC. So:

- The user can add a **manual device** (`man:` id, name and IP) and place it in the tree and in a VLAN.
- Firewalls between VLANs often block ping. A failed ping across VLANs is **Unknown**, never "Down" (see Live ping).

**Display (all optional toggles, none changes the layout):**

- Node border/fill tint from the VLAN colour, **plus a small `V20` badge** so colour is never the only cue.
- A legend listing the site's VLANs. Click a VLAN to **filter**: nodes in that VLAN stay normal, others dim. Trunk links carrying that VLAN stay highlighted.
- **Group by VLAN:** soft translucent regions behind the nodes of each VLAN (a view option, drawn from the same positions).
- **Suggested VLAN:** if a device's current IP lies in a VLAN's `subnet` and `vlan` is unset, show a "suggested V20" badge. One click saves it. Never saved automatically.
- **Later lint (derived, not stored):** a node in VLAN 20 whose path to the router includes a link that does not carry VLAN 20 gets a warning "VLAN 20 not carried on the uplink of Switch: Office". This is the feature that really helps untangle a VLAN network.

## Live ping

Engine module `pulse.rs` (plain name, `//! ` line first). No UI types.

- **Input:** a list of targets (`NodeId`, `IpAddr`) with an interval. **Output:** `Status` per id, delivered to the UI by channel; the UI redraws only when something changes.
- **How:** Windows ICMP echo through `IcmpSendEcho` (iphlpapi, via windows-sys, wrapped in one small safe function). Never spawn `ping.exe`, never build a shell string. Validate the address before use.
- **Who is pinged:** only nodes that matter right now, not the whole map. Default: the children of the focused hub (or the visible, expanded nodes), every 2 s; everything else every 10 s or not at all. Hubs are pinged only if they have an `address`. Concurrency is capped. Pinging stops when Map Builder closes or Live is switched off. A new run cancels the old one (as search does).
- **Consent (decided):** a **Live** toggle in the toolbar, **off until the user switches it on**. It is not saved as on: every time Map Builder opens, Live starts off. Pings are local-network traffic, not internet requests, but the app stays quiet unless asked.
- **State machine:** `Unknown` (never answered, or blocked/not pinged), `Up`, `Degraded` (high RTT or some loss), `Down`. A node becomes `Down` only after N consecutive misses (default 3) to avoid flapping. Wi-Fi phones that sleep do not answer ICMP: `PingMode::Never` (or `Auto` treating mobile Wi-Fi as `Unknown` rather than `Down`). ARP presence from the scanner can be used as a second signal when ICMP is blocked.
- **Stats per node:** last RTT, average, loss % over a window, last-up time, a short history ring buffer (for example 120 samples, memory only).
- **Fault isolation (the real value of the tree):** a hub without an address is `Suspect` when it has at least two fixed children and **all** of them are `Down`. A hub with an address uses its own ping, and its subtree is shown as "behind a down switch". Hubs show a roll-up badge such as `11/12 up`.
- **Display:** a status dot **with a shape** (filled, ring, cross) so colour is not the only cue, tooltip with RTT/loss/last seen, optional "latency heat" colouring of the link by RTT, a small sparkline in the details panel. Nothing here is saved in the site file. Optionally, state changes can be written to the existing activity log (off by default).

## Focus on a subtree ("only what is below this switch")

- Right-click a hub, **Focus here** (keyboard route too). The hub becomes the centre of the layout, only its descendants are drawn, and its own uplink appears as a stub `↑ Router`.
- A **breadcrumb** shows the path: `Router › Switch: Office › Desk switch`. Click any step to move the focus. `Esc` or **Up one level** goes back.
- **Collapse vs focus:** collapse hides one hub's children but keeps the rest of the map; focus hides everything outside the subtree.
- Live ping, VLAN filter and search all apply **inside** the focus. Pings are scoped to the focused subtree automatically.
- **Trace upstream:** select a device to highlight its path to the router (pure function `path_to_root`), useful for "what does this depend on?".
- Focus is view state (not saved in the site file). Remembering the last focus is optional.

## Layout

Pure function in the engine, unit-testable, no egui types:
`layout(&Merged, &LayoutOptions { root, collapsed }) -> Vec<PlacedNode>`

- **Radial tree.** The root (router, or the focused hub) in the centre. Its direct children on ring 1, spaced evenly. Each hub's children fan out in the wedge given to that hub on the next ring. Wedge size is proportional to its number of descendants.
- **Collapsed hubs** show one node with a count badge (`Switch 2 · 14`).
- **Dragged positions** (`pos`) override the computed ones.
- **Mobile nodes:** dashed link. **Unseen nodes:** greyed.
- **Deterministic:** same input, same layout (children sorted by name then id). Independent of status and filters (principle 5).
- **Scale:** hubs with many children collapse by default above a threshold; the view culls what is off-screen. Measure with the built-in `--bench`.

## UI

Follow `ui.rs` for look and widgets. Cards, rounded corners, accent colour, light and dark.

```text
+----------------------------------------------------------------------+
| Map Builder   [+ Add switch/AP]  [Live]  [VLANs v]  [Search...]  [Fit]  |
| Router > Switch: Office                                (breadcrumb)  |
+------------------+---------------------------------------------------+
| Uncategorised 5  |                                                   |
|  • phone-ab12  * |        radial diagram (pan + zoom)                |
|  • 192.168.1.44  |                                                   |
|  • printer       |                                                   |
| (* = new)        |                                                   |
+------------------+------------------------+--------------------------+
|                                           | Details: name, MAC, IP,  |
|                                           | VLAN, uplink, ping graph |
+-------------------------------------------+--------------------------+
```

- **Assign:** drag a device from the tray or the map onto a hub or the router. Right-click **Move to…**. Multi-select for bulk moves.
- **Edit:** add/rename/delete hub, add manual device, set fixed/mobile, link details, VLAN, tags, note, Merge into…, Forget.
- **Undo/redo** for every edit (principle 4).
- **Search and filters:** name, MAC, IP, vendor, kind, tag, VLAN, status. Non-matches dim, they do not move.
- **Outline view:** the same data as an indented keyboard-navigable list. Required for keyboard and screen-reader use. Every icon button has a tooltip and an accessible name.
- **Redraw only on change.** Merge and layout run off the UI thread if slow.
- **Hidden flag** `--screenshot map` (match the existing flag style) to check the view without the keyboard. Screenshots use only invented devices.

## Device cards

Every node on the diagram is a **card**. A device card shows, from the top:

1. **First row**, in bold, always shown. It is the first of these that exists:
   1. **Friendly name**, the name or note typed in the main list ("Friendly name" in device details). It wins over everything, so a friendly name or a comment replaces the hostname here.
   2. The name given on the map (a switch, an access point, a manual device).
   3. The hostname the network gives.
   4. The name last seen, kept for a device that is away.
   5. A stand-in: **Unnamed device**, drawn faint and in italics so it can't be mistaken for a name. (It is not the MAC or the IP: those have their own rows.)
2. **IP** (from the scan; for a manual device, the address typed in).
3. **MAC** (monospace).

**What a card shows is configurable.** A row of toggle chips above the diagram (and the same list on the Map page in Settings) turns these on and off:

| Field | Shows | Default |
|---|---|---|
| Name | bold title, cannot be turned off | on |
| IP | current address | on |
| MAC | hardware address | on |
| Hostname | the name the network gives, useful when the friendly name hides it | off |
| Vendor | maker from the MAC | off |
| Ping time | last round trip (`6 ms`), `no reply`, `not asked`; reads `Live is off` while Live is off | off |
| Last seen | `now`, `4 min ago`, `2 h ago` | off |
| VLAN | `VLAN 20`, or a faint `VLAN not stated` | off |
| Port or link | `port 5`, `Wi-Fi 5 GHz`, from the uplink details | off |

Rules:

- **Setting.** Stored in `settings.json` as one flat field, `map_card_fields` (a list of the field names above). It is read tolerantly like every setting: unknown names are dropped, `name` is always kept, an empty or damaged list falls back to the defaults. Changes apply at once and the JSON file reloads live.
- **Cards grow with their fields.** Height follows the number of lines, so layout must take card size into account (width fixed, height from the field count). The layout function gets the field count as an input; this is the one place status-free layout depends on a setting.
- **The Live status mark is not a field.** When Live is on, every card gets its status mark (filled = up, ring with x = down, hollow = unknown) whatever the fields say. The "Ping time" field only adds the number.
- **One name everywhere.** Renaming a device on the map writes **Friendly name** in the main list, not a second name. The map keeps its own name only for things the list does not know: switches, access points, manual devices, and a device that has been forgotten.
- **Switches and access points** have no IP unless they are managed, so their card adapts:
  - First row: the name, with a small kind icon (switch, AP, hub) and the green tint. No placeholder is needed, a hub always has a name.
  - **IP row:** the address if one was typed in (**managed**: it can be pinged and gets its own status mark with Live on). Otherwise, when the IP chip is on, a faint `no IP · unmanaged`.
  - **MAC row:** only if one was typed in (a managed switch may have it); never a placeholder.
  - **Always** a line `N devices` (those hanging directly from it), and with Live on a roll-up such as `3/4 up`. An unmanaged switch has no mark of its own: its health is read from its children (Suspect when all its fixed children are down).
  - The editor for a hub has an optional **Address** field with the hint "leave empty for an unmanaged switch".
- **The router** uses the device card: name (default `Router`), IP (the gateway), MAC, and the roll-up with Live on.
- **Mobile devices** keep a dashed border; devices not sorted yet a dotted one; a new device an amber tint.
- **Too many fields for a crowded map:** a compact card (name only) is used automatically when zoomed far out; the chips are not changed.
- **Accessible name** of a card is the same text as shown, in the same order, plus its status in words.
- **Maybe later:** a separate field set per kind of node, and drag to reorder fields.

## Other planned aspects (all fit the model above without a format change)

- **Device kind/icon** (PC, phone, TV, printer, camera, NAS, IoT), guessed from vendor/hostname, overridable. Stored as a tag or in `extra` until promoted to a field.
- **Tags/rooms** for grouping (`Kids`, `Garage`), drawn as optional backdrops.
- **Link details:** medium, port, speed, Wi-Fi SSID. Already in `Uplink`.
- **Redundant uplinks / loops (STP, LAG, mesh):** `uplinks` is a list, index 0 is primary. v1 draws only the primary.
- **Export:** SVG, PNG, JSON, CSV; read-only CLI/MCP export of the merged map (engine is shared).
- **Change report:** since the last open, which devices are new, moved or gone.
- **Alerts:** notify through the tray when a watched node goes `Down`.
- **Print/PDF** of the diagram.

## Decided

- Live ping is **off until toggled**, and starts off on every open.
- The feature is named **Map Builder** and carries a **BETA** tag (see Beta).
- It lives in the **hamburger menu, above "Mini monitor"**.
- **Live** is off by default and switched on with a small pill button in the toolbar.
- The first open shows a **starter view**; the user edits it, edits are **saved automatically**, and it can be **reset** (see Entry point, first open, saving and reset).
- Settings are kept: preferences in `settings.json`, site data in its own files (see Settings and persistence).

## Entry point, first open, saving and reset

**Entry point (decided).** A **Map Builder** item with the BETA pill in the hamburger menu (`more_menu` in `ui/top.rs`), directly **above "Mini monitor"**. It needs a new `Cmd::Map` in the `Cmd` enum (`ui.rs`). Menu rows there are plain egui buttons, so the BETA pill needs a small custom row (label plus the existing `beta` pill). When a key is chosen, add it to the shortcuts list in `ui/settings.rs`, which lists "Mini monitor / Ctrl+M".

**First open: a starter view, never an empty canvas.** (Wording in the request was "some view"; confirm this reading.) With no saved site, the canvas shows the router in the centre and every discovered device on a faint outer ring, sorted by IP, drawn unattached. These are the Uncategorised devices, shown on the canvas as well as in the tray, so the user sees the whole network at once and starts dragging. Nothing is written to disk yet (a scan alone writes nothing); the first edit creates the site file.

**Edit and save.** There is no Save button. Every edit is saved automatically (debounced, atomic write) and is undoable in the session.

**Reset.** A **Reset** entry in the toolbar's more-menu with three levels. Each asks first and says what will be lost:

1. **Reset layout:** forget dragged positions. The structure and collapsed switches stay.
2. **Unsort devices:** every device back to Uncategorised. Switches, APs and VLANs stay.
3. **Reset everything:** delete the site's switches, VLANs and sorting, back to the starter view.

Each reset is a `MapEdit`, so it can be undone while Map Builder is open. Levels 2 and 3 also keep a copy first, `<site>.reset.bak` (one slot, replaced by the next reset), so the work can be recovered after closing. Reset never touches the `map_` preferences in `settings.json`.

**Live button.** A small pill switch labelled **Live** in the toolbar, **off by default**. Off: outline pill, grey dot. On: filled in the accent colour, and the dot flashes briefly each time a round of pings finishes. It must not animate constantly, because the app redraws only on change. Tooltip: "Live ping is off. Click to ping the devices in view." Keyboard-toggleable, with an accessible name that states the current state.

## Beta

- The feature is labelled **BETA** until it graduates. Nothing new needs drawing: `ui/widgets.rs` already has the BETA pill (`beta`), the side-list tail (`Tail::Beta`) and the page heading (`heading_beta`), and the Settings `PAGES` table has a beta flag per page.
- Put the tag on: the Map Builder entry (button or side-list item), the Map Builder heading, its Settings page, and the README section.
- The display name is **Map Builder** (decided), kept in one constant (`MAP_NAME`) so a later rename is a one-line change.
- What beta promises the user: the site file format may still change, **but never loses their work**. Every time the `version` goes up, the old file is first kept as `<site>.v<old>.bak` (once per version), older versions still load, and unknown fields survive.
- Graduating = remove the flag in each of those places and say so in the release notes.

## Settings and persistence

Two kinds of data, kept apart on purpose. Reuse what `store.rs` already does: `%APPDATA%\NetScan`, per-key tolerant reading (`parse_config`), clamping in `tidy`, temp-file-then-rename (`write`), "known text" so outside edits are not overwritten, live reload (`edited_config`), a damaged file moved to `*.damaged.json`.

**1. Preferences go in `settings.json`** (the existing `Config`). Keep them **flat with a `map_` prefix**, like the other fields. `parse_config` works per top-level key, so a nested object would be thrown away whole because of one bad value. Proposed fields, all with defaults and clamps:

| Field | Default | Clamp |
|---|---|---|
| `map_ping_interval_secs` (focused/visible nodes) | 2 | 1..=60 |
| `map_ping_background_secs` (others; 0 = not at all) | 10 | 0..=3600 |
| `map_ping_misses` (misses before Down) | 3 | 1..=10 |
| `map_collapse_over` (hub collapses above this many children) | 12 | 3..=200 |
| `map_color_vlans` | true | |
| `map_group_vlans` | false | |
| `map_show_unseen` | true | |
| `map_last_site` (file name of the last map) | "" | checked before use |
| `map_card_fields` (what a card shows) | `["name","ip","mac"]` | known names only, `name` always kept |

Not saved: the Live toggle, selection, search text, filters. Changes in Options apply at once, the JSON file stays editable and reloads live, as for every other setting. Add a **Map** page to the Settings `PAGES` table with the beta flag (the array grows from 10 to 11 entries; the search over page names uses it, so check that).

**2. Site data goes in its own files**, `%APPDATA%\NetScan\maps\<site>.json`, not in `settings.json`. It is user data like `devices.json`, it can grow, and a bad node must not reset the user's settings. Rules:

- **Same safety as settings, per file.** The single static `KNOWN` in `store.rs` holds the last-read text of `settings.json` only. Generalise it to one entry per file (a small `JsonFile` helper: read, known text, atomic write, damaged copy, edited-outside check) and use it for settings and sites alike.
- **A damaged node is not deleted.** Skipping a node that fails to parse would erase it on the next save. Keep its raw JSON in `Site.quarantine` (a list of `{list, value}`) and write it back untouched, and show a notice "1 entry could not be read".
- **View state** (zoom, pan, last focus, tray width) is stored in an optional `view` block of the site file, written when Map Builder closes and after edits, **never on every pan or zoom**. A change to `view` alone must not count as an outside edit or trigger a reload.
- **Settings the user can lose by upgrading**: none, because of the `.bak` copy and `extra` rules above.

**Traps to handle in code:**

- **Uninstall.** `install.rs` `remove_data` deletes only the files it names, and a folder only if that leaves it empty. Add the `maps` folder: remove our own `*.json`, `*.json.new`, `*.bak` and `*.damaged.json` inside it, then the folder only if empty. Extend the test `removing_the_settings_spares_files_of_others` so a file of someone else in `maps/` survives.
- **File names.** Generated or sanitised, never raw user text (names and paths are checked before use).
- **Privacy.** Site files hold MACs and device names. They never go in the repo; tests and screenshots use invented MACs and names only.

## Step 1 status (`feature/map/model`)

Built and tested (184 tests pass), no screen yet (`mod map` is marked `allow(dead_code)` until step 3 uses it; remove that then):

- `app/src/map.rs`: `NodeId`, `Node`, `Uplink`, `Vlan`, `Site` (parse tolerant, repair, quarantine, `extra` kept), `Edit` and `Site::apply` with every rule, `Editor` (undo/redo by whole copies, no-op edits not kept), `merge` with scan results (`Seen` in, `Merged`/`Entry` out), site matching (`pick_site`, `match_key`), safe file names (`file_stem`, `valid_stem`, `unique_stem`), `SiteFile` (load, edited, save, `.v<old>.bak`, `.damaged.json`, `.reset.bak`), `sites()`, `tidy_settings`.
- `app/src/store.rs`: `JsonFile` (known text per file; settings now use it, behaviour unchanged), `maps_dir`, `write_path`, and the `map_` fields of `Config`.
- `app/src/install.rs`: uninstall removes our files in `maps/` only.
- Decisions made while building: kind is one flat enum (`router|switch|ap|hub|other|device`); a node that fails to parse as a whole is set aside whole (not field by field); `Reset::All` keeps set-aside entries; moving a node to a new parent keeps its medium but drops port, speed, SSID and trunk VLANs (they belonged to the old port); an address that is merged into another device cannot be placed or moved; `Edit::ChangeVlan` replaces a VLAN definition.
- `Seen` carries both the hostname (`name`) and the friendly name (`friendly`); `merge` turns them into the first row (`Entry.name`, `placeholder`, `hostname`) and marks managed switches (`Entry.managed`).
- Not in step 1: the `view` block is kept as raw JSON (its fields come with the view), the ping fields are stored but unused, and `Seen` takes the IP as the app's `u32`.

## Step 2 status (`feature/map/layout`)

Built and tested (198 tests pass), still no screen: `app/src/map/layout.rs`.

- `layout(&Merged, &Options { root, show_unseen, show_unsorted }, size_of_card) -> Layout { cards, links, bounds }`. Pure, no drawing types.
- **Rings.** The root (router, or the focused switch) at (0, 0). Each switch's devices share the angular slice of the switch, in proportion to how many cards hang below it (a collapsed switch counts as one). A ring's radius is the least that keeps neighbours apart, and at least one card diagonal beyond the ring inside it, so no two cards can touch whatever their height. Tested on a busy map and with cards of different heights.
- **Order is steady.** Switches first by name, then devices by MAC. It does not use hostnames or status, because those come and go with the scan (a test caught this: sorting by the shown name moved cards when a device went away).
- **Unsorted ring.** Devices with no place go on one outermost ring (only around the router), joined to it by faint links. On the first open this is the whole picture.
- **Collapsed** switches show a `hidden` count. **Dragged** places (`pos`) replace the computed place of that card only.
- `Entry` gained `pos` and `collapsed` for this.
- Card size comes from the caller (`card_size(lines)`), so the card fields setting only has to pass the line count.

## Step 3 status (`feature/map/view`)

A read-only window, `app/src/ui/map.rs`, opened from the hamburger menu above Mini monitor (BETA pill, `Ctrl+Shift+M`, `Cmd::Map`; also `--open map` and `--demo` for pictures).

- Shows the saved site (last used, else the first, else a new empty "Home"), its cards on a pannable and zoomable canvas ("Fit" button), and the uncategorised list at the left.
- **Card fields** are the setting `map_card_fields` (default `ip`, `mac`), toggled with chips and applied at once. `card_lines()` builds the lines of a card (pure, tested): friendly name / name first, then the chosen fields; a switch shows `no IP · unmanaged` or its address, and `N devices`.
- Text hides when zoomed out (name only under 55 %, nothing under 30 %).
- Nothing is written yet: no edits, no starter-view auto-save, no Live pill, no Settings page. Those come with the next steps.
- `mod map` keeps `#[allow(dead_code)]` until the editing steps use the rest of the model.

## Step 4 status (`feature/map/outline`)

The window now edits the map, and saves it after every edit (the file is created by the first edit of a new map; never in `--demo`).

- **Sorting:** drag a device from the Uncategorised list onto a switch card, or drag a card onto another card; or pick the card and use "Under: ..." (a combo box, so there is a keyboard route). Dropping on empty canvas keeps the card where it was let go (`SetPos`).
- **Selection bar** (click a card): Under, Rename (devices: writes "Friendly name"; switches: the map name), Address (switches), Hide/Show its devices, Delete (devices go back to Uncategorised), "Moves around" (dashed link), Forget (a saved device that is away).
- Toolbar: Add switch, Add access point (under the selected switch, else the router), Undo, Redo (`Ctrl+Z`, `Ctrl+Y`).
- All edits go through `Editor::apply`, so every rule of the model is checked in one place and an error shows as a red line.

## Step 5 status (`feature/map/focus`)

"Focus here" in the selection bar draws only that switch and what hangs below it, with the switch in the middle (the layout takes it as `root`). A breadcrumb "Whole network › Office › Rack" goes back up with a click. The focus is not saved; a switch that is deleted ends it. The uncategorised ring is drawn only around the router.

## Step 6 status (`feature/map/vlan`)

- A "VLANs" row lists the map's VLANs (colour dot, number, name); click one to rename or delete it; "Add VLAN" takes `10 Guests`.
- The selection bar has a "VLAN" box for the picked card, and a "Use VLAN n" button when the address belongs to a VLAN's subnet. The suggestion is never applied by itself.
- A card with a VLAN has its colour as a stripe on the left (setting `map_color_vlans`, on by default); a VLAN number with no entry in the list gets a grey stripe.
- Not yet: grouping by VLAN (`map_group_vlans`), trunk VLANs per link, and the "not carried on trunk" check.

## Step 7 status (`feature/map/pulse`)

- `app/src/map/live.rs`: `Pinger` on its own thread, real echo requests through `net::echo` (no `ping.exe`), 16 addresses at a time. A device is Down only after `map_ping_misses` misses in a row (`Track::record`, tested).
- Toolbar switch **Live ping**, off every time the window opens and when it closes. Only the cards on the screen are asked. The thread wakes the window only when a state changes (not for a new time).
- Marks: filled dot = up, ring with a cross = down, hollow ring = not known (shape, not just colour). A switch shows `3/4 up` in place of `4 devices`; an unmanaged switch whose devices all stopped answering gets an amber ring ("may be off").
- Not done: `map_ping_background_secs`, the per-node ping mode (`PingMode`), ping times on the card line (the "Ping time" field shows what the scan last measured), writing results to the activity log.

## Step 8 status (`feature/map/polish`)

- Settings page **Map Builder** (BETA): colour by VLAN, show devices that are away, ping interval, misses before down. Searchable like the other pages.
- Toolbar **Reset** menu: forget dragged places (no question), unsort all devices, start the map again (the last two ask first, keep the file as `<site>.reset.bak` and can be undone with `Ctrl+Z`).
- Still open: sites chosen by gateway or subnet with a prompt, group-by-VLAN regions, trunk VLANs per link, `map_ping_background_secs`, per-node ping mode, ping in the activity log, a picture for the README.

## Suggested build order

Each step is its own branch from `dev` (see global worktree rules) and its own PR. Fields for later steps already exist in the model from step 1 (defaulted, ignored by the UI until their step).

1. `feature/map/model` — `map.rs`: types, ids, MAC normalising, `MapEdit` commands with cycle check, merge with scan results, JSON load/save (atomic, `extra` and `quarantine` preserved, `.bak` on version change), site matching. Generalise `KNOWN` into the per-file `JsonFile` helper in `store.rs`, add the `map_` fields to `Config` with clamps, and extend uninstall for `maps/`. Tests first.
2. `feature/map/layout` — radial layout with `root`, collapse, overrides. Tests.
3. `feature/map/view` — egui view with the **BETA** tag: tray, diagram, pan/zoom, drag to assign, add/edit hub, undo/redo, and the beta-flagged Map page in Settings.
4. `feature/map/outline` — keyboard/outline view, tooltips, accessible names.
5. `feature/map/focus` — focus, breadcrumb, trace upstream, search and filters (dimming).
6. `feature/map/vlan` — VLAN list editor, node VLAN, badges and tint, VLAN filter, group-by-VLAN, suggested VLAN.
7. `feature/map/pulse` — ping engine, status model, Live toggle, dots/sparkline, roll-ups, suspect hubs.
8. `feature/map/polish` — screenshot flag, README section and picture, export, CLI/MCP read-only output, VLAN lint.

## Tests (plain-statement names)

Model and storage:
- `a_new_device_goes_to_uncategorised`
- `a_categorised_device_keeps_its_parent_after_reload`
- `moving_a_switch_under_itself_is_refused`
- `a_device_cannot_be_a_parent`
- `deleting_a_switch_sends_its_devices_to_uncategorised`
- `mac_addresses_compare_equal_in_any_case_and_separator`
- `an_unseen_device_stays_on_the_map_greyed_out`
- `a_damaged_node_does_not_stop_the_file_loading`
- `an_older_file_version_still_loads`
- `unknown_fields_survive_a_save`
- `a_scan_alone_does_not_write_the_file`
- `a_random_mac_is_recognised`
- `two_sites_do_not_share_a_map`
- `undo_restores_the_state_before_a_move`

Layout and focus:
- `the_same_input_gives_the_same_layout`
- `a_collapsed_switch_hides_its_children`
- `status_changes_do_not_move_nodes`
- `focus_shows_only_the_subtree`
- `the_path_to_the_router_lists_every_switch_above`

VLAN:
- `a_vlan_outside_1_to_4094_is_refused`
- `an_unstated_vlan_is_not_vlan_1`
- `a_device_in_a_vlan_subnet_gets_a_suggestion_not_a_change`
- `a_trunk_missing_a_vlan_is_reported`

Ping:
- `a_node_goes_down_only_after_several_missed_pings`
- `a_blocked_ping_is_unknown_not_down`
- `a_switch_is_suspect_when_all_its_fixed_children_are_down`
- `mobile_children_do_not_make_a_switch_suspect`
- `ping_targets_are_checked_before_use`

## Open decisions (ask the user before building)

1. Nesting hubs: assumed **yes**, the model allows it.
2. Deleting a hub: children to Uncategorised (assumed) or to the hub's parent?
3. Random-MAC phones: manual merge only in v1 (assumed).
4. Keyboard shortcut for Map Builder (Ctrl+M is the mini monitor; pick a free key from the shortcuts list in `ui/settings.rs`).
5. Ping stored in the activity log: off by default (proposed)?
6. Sites: auto-pick by gateway/subnet with a prompt (proposed), or always ask?
7. Whether VLAN "group by VLAN" regions are needed in the first VLAN release, or tint and badges only.

## Out of scope for now

- Automatic discovery of topology (LLDP, SNMP bridge tables, router APIs). If added later, it only **suggests** parents and never overwrites the user's choices.
- Floor plans and physical positions.
- Drawing more than one uplink per node.
- Anything that sends data off the PC.
