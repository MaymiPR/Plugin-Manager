import os, sys
from PIL import Image
src, out = sys.argv[1], sys.argv[2]
jobs = {  # source -> (target name, crop box in 2x source pixels or None)
    'ample-tab.png': ('hero.png', None),
    'details.png': ('ample-details.png', (0, 380, 2360, 1150)),
    'install-progress.png': ('pluginmanager-progress.png', (1395, 918, 2330, 1372)),
    'sonnox-tab.png': ('sonnox.png', (0, 0, 2360, 920)),
    'settings.png': ('pluginmanager-settings.png', (550, 80, 1810, 1440)),
}
os.makedirs(out, exist_ok=True)
for s, (name, box) in jobs.items():
    im = Image.open(os.path.join(src, s)).convert('RGB')
    if box: im = im.crop(box)
    w = round(im.width * 1600 / 2360) if im.width < 2360 else 1600
    w = max(w, min(im.width, 900))
    im = im.resize((w, round(im.height * w / im.width)), Image.LANCZOS)
    q = im.quantize(colors=256, method=Image.Quantize.FASTOCTREE, dither=Image.Dither.NONE)
    p = os.path.join(out, name); q.save(p, optimize=True)  # small files for the README
    print(f'{name:24} {im.size} {os.path.getsize(p)//1024} KB')
