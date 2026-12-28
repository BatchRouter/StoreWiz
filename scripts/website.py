#!/usr/bin/env python3
"""Put the library into the built website. BuildWiz runs this with the website's folder in SITE.

A run that publishes takes the newest versions from GitHub. Every other run uses the entries as they are."""

import os
import sys
import tempfile
from pathlib import Path

import follow
import library

try:
    site = Path(os.environ["SITE"])
    if os.environ.get("PUBLISH") == "true":
        with tempfile.TemporaryDirectory(prefix="storewiz-kit-") as folder:
            live = follow.published()
            found = follow.newest_library(library.kit(Path(folder)), live=live).found
            stars, resources, _ = follow.web_metadata(live)
            library.build(site, found=found, stars=stars, resources=resources)
    else:
        library.build(site)
except library.Invalid as error:
    sys.exit(str(error))
