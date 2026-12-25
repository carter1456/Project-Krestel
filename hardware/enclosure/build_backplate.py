#!/usr/bin/env freecadcmd
"""Project Krestel - starter 12 mm extended backplate for the Orbic Speed RC400L.

DRAFT / STARTER MODEL. Every dimension below is a PLACEHOLDER until the real
RC400L is measured with calipers. Run with:

    freecadcmd build_backplate.py

Outputs (next to this script):
    krestel-backplate-draft.FCStd
    krestel-backplate-draft.stl
    krestel-backplate-draft.step

Coordinate system: X = length, Y = width, Z = depth.
Z = 0 is the OUTSIDE rear face (the face you see looking at the back of the
device). The open mating side faces +Z, toward the hotspot body.
"Upper-left" follows docs/wiring.md: X small, Y large.
"""

import os
import sys

import FreeCAD as App
import Part
import Mesh
import MeshPart

# ===========================================================================
# PARAMETERS (mm) - ALL PLACEHOLDER - CALIPER-MEASURE YOUR RC400L
# ===========================================================================
OUTER_LENGTH = 105.0        # PLACEHOLDER - CALIPER-MEASURE YOUR RC400L (overall length)
OUTER_WIDTH = 66.0          # PLACEHOLDER - CALIPER-MEASURE YOUR RC400L (overall width)
SHELL_DEPTH = 12.0          # added rear depth (spec: 12 mm deeper rear housing)
WALL = 2.0                  # side wall thickness
FLOOR = 2.0                 # outside rear wall thickness
CORNER_R = 6.0              # PLACEHOLDER - CALIPER-MEASURE YOUR RC400L (corner radius)

# Snap-lip rim flange on the mating side (fits inside the RC400L body rim)
SNAP_LIP_HEIGHT = 1.5       # PLACEHOLDER - CALIPER-MEASURE YOUR RC400L (lip engagement depth)
SNAP_LIP_WALL = 1.2         # PLACEHOLDER - CALIPER-MEASURE YOUR RC400L (lip thickness)
SNAP_LIP_INSET = 0.3        # PLACEHOLDER - CALIPER-MEASURE YOUR RC400L (gap to body rim)
SNAP_LIP_CLEARANCE = 0.2    # PLACEHOLDER - printing tolerance for the lip fit

# Interior ribs / dividers
RIB_T = 1.6                 # rib thickness
RIB_H = 4.0                 # rib height above the inside floor
STANDOFF_OD = 5.0           # standoff outer diameter
STANDOFF_H = 3.0            # standoff height above the inside floor
STANDOFF_PILOT_D = 1.6      # pilot hole for M2 self-tapping screw (0 = no hole)

# Rear thermal vents (slots through the outside floor near the boost zone)
VENT_COUNT = 5
VENT_LENGTH = 14.0
VENT_WIDTH = 1.8
VENT_PITCH = 4.0

# SMA / helical antenna hole, upper-left side wall
SMA_HOLE_D = 6.5            # PLACEHOLDER - match your SMA bulkhead / antenna mount
SMA_BOSS_OD = 10.0
SMA_BOSS_LEN = 3.0
SMA_CENTER_Z = 6.5          # height of hole center above outside rear face

# Cable / USB-C clearance notch on the bottom side wall (Y = 0)
USBC_NOTCH_W = 12.0         # PLACEHOLDER - CALIPER-MEASURE YOUR RC400L (USB-C opening + plug)
USBC_NOTCH_DEPTH = 4.0      # PLACEHOLDER - how far down from the mating rim the notch goes
USBC_NOTCH_CENTER_X = 52.5  # PLACEHOLDER - CALIPER-MEASURE YOUR RC400L (USB-C position)

# Optional debossed mark on the outside rear face
ADD_DEBOSS_TEXT = True
DEBOSS_TEXT = "KRESTEL"
DEBOSS_SIZE = 7.0
DEBOSS_DEPTH = 0.6
FONT_CANDIDATES = [
    "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
    "/usr/share/fonts/truetype/liberation/LiberationSans-Bold.ttf",
    "/usr/share/fonts/truetype/liberation2/LiberationSans-Bold.ttf",
]

STL_LINEAR_DEFLECTION = 0.05
STL_ANGULAR_DEFLECTION = 0.35

HERE = os.path.dirname(os.path.abspath(__file__)) if "__file__" in globals() else os.getcwd()
BASE = os.path.join(HERE, "krestel-backplate-draft")


# ===========================================================================
# Helpers
# ===========================================================================
def rrect_prism(x, y, z, lx, ly, h, r):
    """Rounded-rectangle prism; (x, y) is the min corner."""
    r = max(0.01, min(r, lx / 2.0 - 0.01, ly / 2.0 - 0.01))
    box_a = Part.makeBox(lx - 2 * r, ly, h, App.Vector(x + r, y, z))
    box_b = Part.makeBox(lx, ly - 2 * r, h, App.Vector(x, y + r, z))
    shape = box_a.fuse(box_b)
    for cx in (x + r, x + lx - r):
        for cy in (y + r, y + ly - r):
            shape = shape.fuse(Part.makeCylinder(r, h, App.Vector(cx, cy, z)))
    return shape.removeSplitter()


def box(x, y, z, lx, ly, lz):
    return Part.makeBox(lx, ly, lz, App.Vector(x, y, z))


# ===========================================================================
# Build
# ===========================================================================
def build():
    L, W, D = OUTER_LENGTH, OUTER_WIDTH, SHELL_DEPTH
    notes = []

    # Outer shell
    shell = rrect_prism(0, 0, 0, L, W, D, CORNER_R)

    # Snap-lip rim flange: a thin wall rising from the mating rim, inset from the outside
    lip_out = SNAP_LIP_INSET + SNAP_LIP_CLEARANCE
    lip_outer = rrect_prism(lip_out, lip_out, D - 0.01, L - 2 * lip_out, W - 2 * lip_out,
                            SNAP_LIP_HEIGHT + 0.01, CORNER_R - lip_out)
    lip_inner_in = lip_out + SNAP_LIP_WALL
    lip_inner = rrect_prism(lip_inner_in, lip_inner_in, D - 0.02,
                            L - 2 * lip_inner_in, W - 2 * lip_inner_in,
                            SNAP_LIP_HEIGHT + 0.04, CORNER_R - lip_inner_in)
    lip = lip_outer.cut(lip_inner)
    shell = shell.fuse(lip)

    # Hollow interior cavity, open toward +Z (through the lip)
    cav_r = max(0.5, CORNER_R - WALL)
    cavity = rrect_prism(WALL, WALL, FLOOR, L - 2 * WALL, W - 2 * WALL,
                         D + SNAP_LIP_HEIGHT - FLOOR + 1.0, cav_r)
    shell = shell.cut(cavity)

    # ----- Interior bays (rib outlines) -----
    ix0, iy0 = WALL, WALL
    ix1, iy1 = L - WALL, W - WALL
    ribs = []

    def rib_x(x, y_a, y_b, h=RIB_H):
        ribs.append(box(x - RIB_T / 2.0, y_a, FLOOR - 0.01, RIB_T, y_b - y_a, h + 0.01))

    def rib_y(y, x_a, x_b, h=RIB_H):
        ribs.append(box(x_a, y - RIB_T / 2.0, FLOOR - 0.01, x_b - x_a, RIB_T, h + 0.01))

    # Bay boundaries (PLACEHOLDER positions - adjust to your real module sizes)
    split_y = 36.0          # horizontal divider: upper bays vs lower bays
    cc_x1 = 40.0            # CC1101 bay: upper-left, X WALL..40
    esp_x1 = 74.0           # ESP32-S3 bay: upper-middle, 40..74 (right of that: shield/keep-out zone)
    boost_x1 = 38.0         # boost converter bay: lower-left
    hub_x1 = 68.0           # micro-hub pocket: lower-middle; Wi-Fi bay lower-right

    rib_y(split_y, ix0, ix1)                 # main horizontal divider
    rib_x(cc_x1, split_y, iy1)               # CC1101 | ESP32-S3
    rib_x(esp_x1, split_y, iy1, h=2.5)       # ESP32-S3 | shield keep-out (lower rib)
    rib_x(boost_x1, iy0, split_y, h=RIB_H + 1.5)   # thermal-spacing divider beside boost
    rib_x(hub_x1, iy0, split_y)              # hub pocket | Wi-Fi bay

    for r in ribs:
        shell = shell.fuse(r)

    # ----- Standoffs (M2 pilot holes) -----
    standoff_pts = [
        (8.0, 42.0), (34.0, 58.0),          # CC1101 bay
        (46.0, 42.0), (68.0, 58.0),         # ESP32-S3 bay
        (44.0, 8.0), (62.0, 30.0),          # micro-hub pocket
        (74.0, 8.0), (97.0, 30.0),          # Wi-Fi sniffer bay
        (8.0, 30.0), (32.0, 8.0),           # boost converter bay
    ]
    for (sx, sy) in standoff_pts:
        post = Part.makeCylinder(STANDOFF_OD / 2.0, STANDOFF_H + 0.01, App.Vector(sx, sy, FLOOR - 0.01))
        shell = shell.fuse(post)
    if STANDOFF_PILOT_D > 0:
        for (sx, sy) in standoff_pts:
            # Pilot starts 0.8 mm above the outside face so the rear floor stays closed.
            pilot_bottom = FLOOR - 1.2
            hole = Part.makeCylinder(STANDOFF_PILOT_D / 2.0, (FLOOR + STANDOFF_H + 1.0) - pilot_bottom,
                                     App.Vector(sx, sy, pilot_bottom))
            shell = shell.cut(hole)

    # ----- SMA boss + hole through the left side wall, upper-left -----
    sma_y = W - 14.0
    boss = Part.makeCylinder(SMA_BOSS_OD / 2.0, SMA_BOSS_LEN + WALL,
                             App.Vector(-SMA_BOSS_LEN, sma_y, SMA_CENTER_Z), App.Vector(1, 0, 0))
    shell = shell.fuse(boss)
    sma_hole = Part.makeCylinder(SMA_HOLE_D / 2.0, SMA_BOSS_LEN + WALL + 4.0,
                                 App.Vector(-SMA_BOSS_LEN - 1.0, sma_y, SMA_CENTER_Z), App.Vector(1, 0, 0))
    shell = shell.cut(sma_hole)

    # ----- USB-C / cable clearance notch on the bottom wall (Y = 0) -----
    notch = box(USBC_NOTCH_CENTER_X - USBC_NOTCH_W / 2.0, -SNAP_LIP_HEIGHT - 1.0,
                D + SNAP_LIP_HEIGHT - USBC_NOTCH_DEPTH,
                USBC_NOTCH_W, WALL + SNAP_LIP_HEIGHT + 2.0 + lip_inner_in,
                USBC_NOTCH_DEPTH + SNAP_LIP_HEIGHT + 2.0)
    shell = shell.cut(notch)

    # ----- Rear thermal vents through the floor, boost zone (lower-left) -----
    total = (VENT_COUNT - 1) * VENT_PITCH
    vx_center = (WALL + boost_x1) / 2.0 + 2.0
    for i in range(VENT_COUNT):
        vy = 8.0 + i * VENT_PITCH
        slot = rrect_prism(vx_center - VENT_LENGTH / 2.0, vy - VENT_WIDTH / 2.0, -1.0,
                           VENT_LENGTH, VENT_WIDTH, FLOOR + 2.0, VENT_WIDTH / 2.0 - 0.01)
        shell = shell.cut(slot)

    # ----- Optional debossed KRESTEL mark on the outside rear face -----
    if ADD_DEBOSS_TEXT:
        font = next((f for f in FONT_CANDIDATES if os.path.exists(f)), None)
        done = False
        if font:
            try:
                import Draft
                if App.ActiveDocument is None:
                    App.newDocument("krestel_text_tmp")
                ss = Draft.make_shapestring(String=DEBOSS_TEXT, FontFile=font, Size=DEBOSS_SIZE,
                                            Tracking=0.5)
                doc = ss.Document
                doc.recompute()
                txt = ss.Shape.copy()
                doc.removeObject(ss.Name)
                bb = txt.BoundBox
                solid_txt = txt.extrude(App.Vector(0, 0, DEBOSS_DEPTH + 0.01))
                # Looking at the outside rear face from -Z mirrors X, so mirror the
                # glyphs to make the mark read correctly from the outside.
                solid_txt = solid_txt.mirror(App.Vector(0, 0, 0), App.Vector(1, 0, 0))
                bb = solid_txt.BoundBox
                tx = L / 2.0 - (bb.XMin + bb.XMax) / 2.0 + 8.0
                ty = 9.0 - bb.YMin
                solid_txt.translate(App.Vector(tx, ty, -0.01))
                cut = shell.cut(solid_txt)
                if cut.isValid() and len(cut.Solids) == 1:
                    shell = cut
                    done = True
            except Exception as exc:  # noqa: BLE001
                notes.append("Deboss text skipped: %s" % exc)
        if not done:
            notes.append("Deboss text not applied (font missing or boolean failed).")
        else:
            notes.append("Deboss text applied.")

    shell = shell.removeSplitter()
    return shell, notes


def check_mesh(mesh):
    res = {}
    res["facets"] = mesh.CountFacets
    res["points"] = mesh.CountPoints
    for name in ("isSolid", "hasNonManifolds", "hasSelfIntersections", "countNonUniformOrientedFacets"):
        try:
            res[name] = getattr(mesh, name)()
        except Exception as exc:  # noqa: BLE001
            res[name] = "n/a (%s)" % exc
    try:
        res["open_edges"] = len(mesh.getPlanarSegments) and None
    except Exception:
        pass
    bb = mesh.BoundBox
    res["bbox"] = (bb.XLength, bb.YLength, bb.ZLength, bb.XMin, bb.YMin, bb.ZMin)
    try:
        res["volume"] = mesh.Volume
    except Exception as exc:  # noqa: BLE001
        res["volume"] = "n/a (%s)" % exc
    return res


def main():
    shape, notes = build()
    print("Shape valid:", shape.isValid(), "| solids:", len(shape.Solids),
          "| closed:", all(s.isClosed() for s in shape.Solids))
    print("Shape volume: %.1f mm^3" % shape.Volume)
    bb = shape.BoundBox
    print("Shape bbox: %.2f x %.2f x %.2f mm (min %.2f, %.2f, %.2f)"
          % (bb.XLength, bb.YLength, bb.ZLength, bb.XMin, bb.YMin, bb.ZMin))
    for n in notes:
        print("Note:", n)

    doc = App.newDocument("krestel_backplate_draft")
    obj = doc.addObject("Part::Feature", "KrestelBackplateDraft")
    obj.Shape = shape
    doc.recompute()
    doc.saveAs(BASE + ".FCStd")
    shape.exportStep(BASE + ".step")

    mesh = MeshPart.meshFromShape(Shape=shape, LinearDeflection=STL_LINEAR_DEFLECTION,
                                  AngularDeflection=STL_ANGULAR_DEFLECTION, Relative=False)
    mesh.write(BASE + ".stl")
    r = check_mesh(mesh)
    print("STL facets:", r["facets"], "| points:", r["points"])
    print("STL isSolid:", r["isSolid"], "| hasNonManifolds:", r["hasNonManifolds"],
          "| hasSelfIntersections:", r["hasSelfIntersections"])
    print("STL volume: %.1f mm^3" % r["volume"] if isinstance(r["volume"], float) else r["volume"])
    b = r["bbox"]
    print("STL bbox: %.2f x %.2f x %.2f mm" % (b[0], b[1], b[2]))
    for ext in (".FCStd", ".stl", ".step"):
        p = BASE + ext
        print("Wrote", p, os.path.getsize(p), "bytes")


main()
