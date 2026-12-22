"""Every bundled font must draw Brazilian Portuguese and code (docs/plano/14 §2.6).

Needs fonttools and brotli (both MIT).
"""

import pathlib
import string
import sys

from fontTools.ttLib import TTFont

LOWER = "áàâãéêíóôõúüç"
REQUIRED = LOWER + LOWER.upper() + "ªº“”‘’—…" + string.ascii_letters + string.digits + string.punctuation

fonts = sorted(pathlib.Path(__file__).parent.glob("*/*.woff2"))
failed = not fonts
for path in fonts:
    drawn = TTFont(path).getBestCmap()
    missing = [c for c in REQUIRED if ord(c) not in drawn]
    failed = failed or bool(missing)
    print(f"{path.name}: {'missing ' + ' '.join(missing) if missing else 'ok'}")
sys.exit(1 if failed else 0)
