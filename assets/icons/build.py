#!/usr/bin/env python3
"""Generates the app icon proposals.

Two masters per concept, as real icon families do:
  *-1024.svg  for 48 px and up (tile with margins, depth, glow)
  *-32.svg    for 16-32 px (near full-bleed tile, fewer elements, thicker strokes)
"""
import math, os

HERE = os.path.dirname(os.path.abspath(__file__))

def squircle(cx, cy, half, steps=None):
    """Rounded square with continuous (G2-ish) corners: flat sides, no bulge.
    Corner radius 22.5 % of the side, like the platform icon grids."""
    r = 2 * half * 0.225
    x0, y0, x1, y1 = cx - half, cy - half, cx + half, cy + half
    k = r * 1.28  # corner starts earlier than a circular arc, then eases in
    c = r * 0.36
    return (f"M{x0 + k:.2f} {y0:.2f}H{x1 - k:.2f}"
            f"C{x1 - c:.2f} {y0:.2f} {x1:.2f} {y0 + c:.2f} {x1:.2f} {y0 + k:.2f}"
            f"V{y1 - k:.2f}C{x1:.2f} {y1 - c:.2f} {x1 - c:.2f} {y1:.2f} {x1 - k:.2f} {y1:.2f}"
            f"H{x0 + k:.2f}C{x0 + c:.2f} {y1:.2f} {x0:.2f} {y1 - c:.2f} {x0:.2f} {y1 - k:.2f}"
            f"V{y0 + k:.2f}C{x0:.2f} {y0 + c:.2f} {x0 + c:.2f} {y0:.2f} {x0 + k:.2f} {y0:.2f}Z")

def svg(size, body, defs=""):
    return (f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {size} {size}" width="{size}" height="{size}">'
            f"<defs>{defs}</defs>{body}</svg>\n")

ACCENT = ('<linearGradient id="accent" x1="0" y1="0" x2="1" y2="1">'
          '<stop offset="0" stop-color="#d4bcff"/><stop offset="1" stop-color="#86aefc"/></linearGradient>')

def dark_tile(size, half, shadow):
    c = size / 2
    path = squircle(c, c, half)
    inner = squircle(c, c, half - size * 0.0015 - 0.75)
    defs = ('<linearGradient id="tile" x1="0" y1="0" x2="0" y2="1">'
            '<stop offset="0" stop-color="#30304a"/><stop offset="1" stop-color="#14141d"/></linearGradient>'
            '<linearGradient id="rim" x1="0" y1="0" x2="0" y2="1">'
            '<stop offset="0" stop-color="#fff" stop-opacity=".22"/>'
            '<stop offset=".45" stop-color="#fff" stop-opacity=".05"/>'
            '<stop offset="1" stop-color="#fff" stop-opacity=".03"/></linearGradient>'
            '<radialGradient id="sheen" cx=".5" cy="0" r=".9">'
            '<stop offset="0" stop-color="#b9a6ff" stop-opacity=".16"/>'
            '<stop offset="1" stop-color="#b9a6ff" stop-opacity="0"/></radialGradient>')
    body = ""
    if shadow:
        defs += ('<filter id="drop" x="-20%" y="-20%" width="140%" height="150%">'
                 '<feDropShadow dx="0" dy="18" stdDeviation="22" flood-color="#000" flood-opacity=".32"/></filter>')
        body += f'<path d="{path}" fill="#14141d" filter="url(#drop)"/>'
    body += f'<path d="{path}" fill="url(#tile)"/><path d="{path}" fill="url(#sheen)"/>'
    sw = max(1.0, size * 0.003)
    body += f'<path d="{inner}" fill="none" stroke="url(#rim)" stroke-width="{sw:.2f}"/>'
    return defs, body

def vivid_tile(size, half, shadow):
    c = size / 2
    path = squircle(c, c, half)
    inner = squircle(c, c, half - size * 0.0015 - 0.75)
    defs = ('<linearGradient id="tile" x1="0" y1="0" x2="1" y2="1">'
            '<stop offset="0" stop-color="#b79cff"/><stop offset=".55" stop-color="#7f8ff8"/>'
            '<stop offset="1" stop-color="#5872ec"/></linearGradient>'
            '<radialGradient id="sheen" cx=".3" cy="0" r="1">'
            '<stop offset="0" stop-color="#fff" stop-opacity=".28"/>'
            '<stop offset=".6" stop-color="#fff" stop-opacity="0"/></radialGradient>'
            '<linearGradient id="rim" x1="0" y1="0" x2="0" y2="1">'
            '<stop offset="0" stop-color="#fff" stop-opacity=".45"/>'
            '<stop offset=".5" stop-color="#fff" stop-opacity=".08"/>'
            '<stop offset="1" stop-color="#000" stop-opacity=".12"/></linearGradient>')
    body = ""
    if shadow:
        defs += ('<filter id="drop" x="-20%" y="-20%" width="140%" height="150%">'
                 '<feDropShadow dx="0" dy="18" stdDeviation="22" flood-color="#1a1440" flood-opacity=".35"/></filter>')
        body += f'<path d="{path}" fill="#5872ec" filter="url(#drop)"/>'
    body += f'<path d="{path}" fill="url(#tile)"/><path d="{path}" fill="url(#sheen)"/>'
    sw = max(1.0, size * 0.003)
    body += f'<path d="{inner}" fill="none" stroke="url(#rim)" stroke-width="{sw:.2f}"/>'
    return defs, body

def chevron(x, y, w, h, sw, paint):
    # x,y = left-top point of the arms' centreline; w,h = centreline box
    return (f'<path d="M{x} {y} L{x + w} {y + h / 2} L{x} {y + h}" fill="none" stroke="{paint}" '
            f'stroke-width="{sw}" stroke-linecap="round" stroke-linejoin="round"/>')

# ---------------------------------------------------------------- A · Prompt
def a_large():
    d, b = dark_tile(1024, 432, True)
    d += ACCENT + '<filter id="glow" filterUnits="userSpaceOnUse" x="0" y="0" width="1024" height="1024"><feGaussianBlur stdDeviation="44"/></filter>'
    # chevron centreline 352..480 x 392..632, stroke 80 -> ink 312..520 x 352..672
    # cursor 560..696 x 604..672, sitting on the lower cap's baseline
    # ink box 312..696, centre 504: 8 px left of centre, the open side of ❯ reads lighter
    b += f'<g opacity=".5" filter="url(#glow)">{chevron(352, 392, 128, 240, 80, "#9f8cff")}</g>'
    b += chevron(352, 392, 128, 240, 80, "url(#accent)")
    b += '<rect x="560" y="604" width="136" height="68" rx="20" fill="#f5e0dc"/>'
    return svg(1024, b, d)

def a_small():
    d, b = dark_tile(32, 15.5, False)
    d += ACCENT
    b += chevron(10, 9.5, 6.5, 13, 4, "url(#accent)")
    b += '<rect x="18.5" y="19" width="6" height="3.5" rx="1" fill="#f5e0dc"/>'
    return svg(32, b, d)

# ---------------------------------------------------------------- B · Panes
def b_large():
    d, b = dark_tile(1024, 432, True)
    d += ACCENT + ('<linearGradient id="activeFill" x1="0" y1="0" x2="1" y2="1">'
                   '<stop offset="0" stop-color="#cba6f7" stop-opacity=".22"/>'
                   '<stop offset="1" stop-color="#89b4fa" stop-opacity=".10"/></linearGradient>')
    # 512 x 512 layout box (256..768), 32 gutters, radius 44 everywhere
    b += '<rect x="256" y="256" width="288" height="512" rx="48" fill="url(#activeFill)"/>'
    b += '<rect x="259" y="259" width="282" height="506" rx="45" fill="none" stroke="url(#accent)" stroke-width="6"/>'
    for y in (256, 528):
        b += (f'<rect x="576" y="{y}" width="192" height="240" rx="48" fill="#fff" fill-opacity=".055"/>'
              f'<rect x="577.5" y="{y + 1.5}" width="189" height="237" rx="46.5" fill="none" stroke="#fff" stroke-opacity=".10" stroke-width="3"/>')
    # text lines in the side panes, on a 36 px rhythm, 32 px inset
    for y, w in ((316, 112), (352, 80), (388, 128), (424, 64)):
        b += f'<rect x="608" y="{y}" width="{w}" height="16" rx="8" fill="#fff" fill-opacity=".16"/>'
    for y, w in ((588, 96), (624, 128), (660, 72)):
        b += f'<rect x="608" y="{y}" width="{w}" height="16" rx="8" fill="#fff" fill-opacity=".16"/>'
    # prompt, centred in the active pane (centre x 400)
    b += chevron(344, 460, 64, 104, 40, "url(#accent)")
    b += '<rect x="430" y="544" width="60" height="40" rx="12" fill="#f5e0dc"/>'
    return svg(1024, b, d)

def b_small():
    d, b = dark_tile(32, 15.5, False)
    d += ACCENT
    b += '<rect x="5" y="5" width="12" height="22" rx="3" fill="url(#accent)"/>'
    b += '<rect x="19" y="5" width="8" height="10" rx="2.5" fill="#fff" fill-opacity=".18"/>'
    b += '<rect x="19" y="17" width="8" height="10" rx="2.5" fill="#fff" fill-opacity=".18"/>'
    b += chevron(8.5, 12.5, 3.5, 7, 2, "#1b1b29")
    return svg(32, b, d)

# ---------------------------------------------------------------- C · Window
def c_large():
    d, b = vivid_tile(1024, 432, True)
    d += ACCENT + ('<linearGradient id="card" x1="0" y1="0" x2="0" y2="1">'
                   '<stop offset="0" stop-color="#262638"/><stop offset="1" stop-color="#15151f"/></linearGradient>'
                   '<filter id="cardShadow" x="-20%" y="-20%" width="140%" height="160%">'
                   '<feDropShadow dx="0" dy="22" stdDeviation="28" flood-color="#1b1446" flood-opacity=".45"/></filter>')
    # card 608 x 480, centred, radius 60 (concentric with the tile corner)
    b += '<rect x="208" y="272" width="608" height="480" rx="60" fill="url(#card)" filter="url(#cardShadow)"/>'
    b += '<rect x="209.5" y="273.5" width="605" height="477" rx="58.5" fill="none" stroke="#fff" stroke-opacity=".12" stroke-width="3"/>'
    # Windows caption glyphs, 24 px, on a 52 px pitch, 44 px from the right edge
    cy, s = 336, 12
    caps = f'<g stroke="#fff" stroke-opacity=".42" stroke-width="7" fill="none" stroke-linecap="round">'
    caps += f'<path d="M{640 - s} {cy}h{2 * s}"/>'
    caps += f'<rect x="{692 - s}" y="{cy - s}" width="{2 * s}" height="{2 * s}" rx="4"/>'
    caps += f'<path d="M{744 - s} {cy - s}l{2 * s} {2 * s}M{744 + s} {cy - s}l{-2 * s} {2 * s}"/></g>'
    b += caps
    # prompt, left-aligned on the card's 72 px inset, optical centre of the body area
    b += chevron(292, 452, 88, 160, 56, "url(#accent)")
    b += '<rect x="420" y="584" width="104" height="56" rx="16" fill="#f5e0dc"/>'
    return svg(1024, b, d)

def c_small():
    d, b = vivid_tile(32, 15.5, False)
    d += ACCENT
    b += '<rect x="5" y="7" width="22" height="18" rx="3.5" fill="#191924"/>'
    b += chevron(9.5, 12, 3.5, 7, 2.25, "url(#accent)")
    b += '<rect x="15" y="17.75" width="5.5" height="2.5" rx=".75" fill="#f5e0dc"/>'
    return svg(32, b, d)

ICONS = {"a-prompt": (a_large, a_small), "b-panes": (b_large, b_small), "c-window": (c_large, c_small)}

if __name__ == "__main__":
    for name, (big, small) in ICONS.items():
        open(os.path.join(HERE, f"{name}-1024.svg"), "w").write(big())
        open(os.path.join(HERE, f"{name}-32.svg"), "w").write(small())
    print("ok")
