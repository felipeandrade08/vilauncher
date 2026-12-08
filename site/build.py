"""Monta index.html a partir de template.html (palmeiras, sol, estrelas e reflexos
com as mesmas formulas do desenho do launcher, app/src/theme.rs)."""
import math, random, pathlib
here = pathlib.Path(__file__).parent
t = (here / "template.html").read_text(encoding="utf-8")
palm = (here / "palm.inc").read_text(encoding="utf-8")
INK = "#0C0618"
palm = (palm.replace('<path d=', f'<path fill="{INK}" d=')
            .replace('<path class="r" d=', f'<path fill="none" stroke="{INK}" stroke-width="1.1" stroke-linecap="round" d=')
            .replace('<path class="l" d=', f'<path fill="none" stroke="{INK}" stroke-width=".62" stroke-linecap="round" d=')
            .replace('<circle ', f'<circle fill="{INK}" '))
CX, CY, R = 1060, 560, 215

def visible(k):  # k: 0 no topo do sol, 1 no horizonte
    return k <= 0.45 or ((k - 0.45) * 9) % 1 >= 0.18 + (k - 0.45) * 0.9

stripes, steps, run = [], 600, None
for i in range(steps + 1):
    y = CY - R + R * i / steps
    hidden = not visible(1 - (CY - y) / R)
    if hidden and run is None: run = y
    if (not hidden or i == steps) and run is not None:
        stripes.append(f'<rect x="{CX-300}" y="{run:.2f}" width="600" height="{y - run + .3:.2f}" fill="#000"/>'); run = None

random.seed(7)
stars = "".join(f'<circle class="star" cx="{random.uniform(0,1600):.0f}" cy="{random.uniform(0,330):.0f}" r="{random.choice([1.1,1.3,1.6])}" fill="#fff" style="--d:{random.uniform(1.8,4.5):.1f}s;animation-delay:-{random.uniform(0,4):.1f}s"/>' for _ in range(95))

rip = []
for i in range(14):
    y = CY + 8 + i * (7 + i * 2.0)
    w = R * 2.1 * (1 - i * 0.05)
    a = max(10, 170 - i * 11) / 255
    rip.append(f'<rect class="ripple" x="{CX - w/2:.1f}" y="{y:.1f}" width="{w:.1f}" height="{2.4 + i*.3:.1f}" rx="1.5" fill="#FF78A0" opacity="{a:.2f}" style="--d:{3 + (i%4)*.7:.1f}s"/>')

x0, x1 = 1110, 1625
isle = [f"{x0 + (x1-x0)*i/30:.1f} {CY + 8 - math.sin(i/30*math.pi)**0.6 * 30 - i/30*8:.1f}" for i in range(31)]
isle = "M" + " L".join(isle) + f" L{x1} {CY+18} L{x0} {CY+18}Z"

def ramp(tt):
    stops = [(0, (255,62,138)), (.55, (255,138,61)), (1, (255,209,102))]
    for (a, ca), (b, cb) in zip(stops, stops[1:]):
        if tt <= b:
            f = (tt - a) / (b - a)
            return "#%02X%02X%02X" % tuple(round(ca[j] + (cb[j]-ca[j]) * f) for j in range(3))
word = "VILAUNCHER"
letters = "".join(f'<span aria-hidden="true" style="--i:{i};color:{ramp(i/(len(word)-1))}">{ch}</span>' for i, ch in enumerate(word))

out = (t.replace("{{PALM}}", palm).replace("{{STRIPES}}", "".join(stripes)).replace("{{STARS}}", stars)
        .replace("{{RIPPLES}}", "".join(rip)).replace("{{ISLE}}", isle).replace("{{LETTERS}}", letters))
(here / "index.html").write_text(out, encoding="utf-8")
print("index.html", len(out), "bytes")
