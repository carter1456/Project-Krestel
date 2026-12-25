# Project Krestel — Starter 12 mm Extended RC400L Backplate (DRAFT)

This is a **starter draft** of the 3D-printed rear housing that replaces the Orbic Speed RC400L
snap-on battery cover and adds about **12 mm** of depth for the sensor backpack.

> **Nothing here is measured from a real RC400L.** Every dimension is a placeholder. Measure your
> own unit with calipers before printing a final version. Print a cheap test fit first.

## Files

| File | What it is |
| :--- | :--- |
| `build_backplate.py` | Parametric FreeCAD 1.0.0 script that builds the model |
| `krestel-backplate-draft.FCStd` | FreeCAD document |
| `krestel-backplate-draft.stl` | Mesh for slicing |
| `krestel-backplate-draft.step` | STEP solid for editing in other CAD tools |

## Features in the draft

* Rounded-corner rear shell, **105 × 66 × 12 mm** shell, **2.0 mm** walls and floor, **R6.0 mm** corners.
* Hollow interior cavity, open toward the hotspot.
* **Snap-lip rim flange** around the mating perimeter (1.5 mm tall, 1.2 mm thick) — placeholder until caliper check.
* Interior ribs splitting the cavity into bays:
  * **CC1101 bay** — upper-left
  * **ESP32-S3 SuperMini bay** — upper-middle (BLE antenna toward the top edge)
  * Shield / keep-out zone — upper-right
  * **Boost converter bay** — lower-left, with a taller thermal-spacing divider rib and rear vent slots
  * **SL2.1A / FE1.1s micro-hub pocket** — lower-middle
  * **Bare-PCB Wi-Fi sniffer bay** — lower-right
* 10 standoffs (5 mm OD, 3 mm tall) with 1.6 mm pilot holes for M2 self-tapping screws.
* **SMA / helical antenna boss + hole** on the upper-left side wall.
* **USB-C / cable clearance notch** on the bottom side wall.
* 5 rear thermal vent slots through the floor near the boost zone.
* Subtle debossed **KRESTEL** mark on the outside rear face (0.6 mm deep).

Bounding box of the exported model: **108.00 × 66.00 × 13.50 mm** — 105 mm shell + 3 mm SMA boss,
and 12 mm shell + 1.5 mm snap lip.

## Caliper checklist — measure on your physical RC400L before printing

| Measurement | Draft value | Parameter |
| :--- | ---: | :--- |
| Overall length of the back cover | 105.0 mm | `OUTER_LENGTH` |
| Overall width of the back cover | 66.0 mm | `OUTER_WIDTH` |
| Corner radius of the back cover | 6.0 mm | `CORNER_R` |
| Inside rim / lip groove the cover snaps into (width, depth) | lip 1.5 mm tall, 1.2 mm thick, 0.3 mm inset | `SNAP_LIP_HEIGHT`, `SNAP_LIP_WALL`, `SNAP_LIP_INSET`, `SNAP_LIP_CLEARANCE` |
| Snap clip positions on the original cover | not modeled | add after inspection |
| USB-C port position and plug clearance on the side | notch 12 mm wide, 4 mm deep, centered at X 52.5 | `USBC_NOTCH_W`, `USBC_NOTCH_DEPTH`, `USBC_NOTCH_CENTER_X` |
| Battery thickness / how much the cover bulges | not modeled | check cavity depth |
| Internal space taken by the Orbic PCB, SIM slot, buttons | not modeled | check for collisions |
| Side button positions | not modeled | add cutouts if the backplate covers them |
| SMA bulkhead or antenna mount diameter | 6.5 mm hole | `SMA_HOLE_D` |
| Real sizes of hub, Wi-Fi board, ESP32-S3 SuperMini, CC1101, boost board | placeholder bay positions | bay split values inside `build()` |
| Screw / standoff positions that line up with the Orbic | placeholder | `standoff_pts` |

Also check the added depth you actually want (spec says 12 mm) against the tallest module plus wire bends.

## Print settings

* **Material: PETG or ABS/ASA recommended over PLA.** The battery, boost converter and modem get warm,
  and PLA can soften in a hot car or pocket near heat.
* Layer height 0.2 mm (0.16 mm for a cleaner snap lip).
* Walls: 3 perimeters or more. Top/bottom: 4 layers or more.
* Infill: 25–40%.
* Orientation: print with the **outside rear face on the bed** (open side up). Ribs, standoffs and the snap lip then print upward without supports. The SMA hole on the side wall may need a small support or prints as a short bridge.
* Vents and the debossed mark print fine in this orientation.
* Test-fit the snap lip before installing electronics; adjust `SNAP_LIP_CLEARANCE`.

## Tweaking and rebuilding

1. Open `build_backplate.py` and edit the parameters at the top (all marked `PLACEHOLDER — CALIPER-MEASURE YOUR RC400L` where relevant).
2. Bay positions are set inside `build()` (`split_y`, `cc_x1`, `esp_x1`, `boost_x1`, `hub_x1`, `standoff_pts`).
3. Set `ADD_DEBOSS_TEXT = False` to skip the KRESTEL mark.
4. Rebuild:

```bash
cd /workspace/project-krestel/hardware/enclosure
freecadcmd build_backplate.py
```

The script prints validity, solid count, volume, bounding box, and STL checks (`isSolid`,
non-manifold, self-intersections), and rewrites the `.FCStd`, `.stl` and `.step` files.
