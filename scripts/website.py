#!/usr/bin/env python3
"""Put the library into the built website. BuildWiz runs this with the website's folder in SITE."""

import os
import sys
from pathlib import Path

import library

try:
    library.build(Path(os.environ["SITE"]))
except library.Invalid as error:
    sys.exit(str(error))
