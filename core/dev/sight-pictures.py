#!/usr/bin/env python3
"""Draws the pictures of Demido's sight trial (DECISIONS L37) into core/crates/demido-core/src/sight/, where the core
embeds them. The same drawings as core/dev/sight-trial.py's (research note 64), drawn ones only: the trial's photos are
other people's, under licences that do not let them be shipped. Run again only to change a picture.

    python3 core/dev/sight-pictures.py
"""
import importlib.util, os
HERE = os.path.dirname(os.path.abspath(__file__))
spec = importlib.util.spec_from_file_location("trial", os.path.join(HERE, "sight-trial.py"))
trial = importlib.util.module_from_spec(spec)
os.environ.setdefault("DEMIDO_REAL_HOME", os.path.expanduser("~/.local/share/demido"))
spec.loader.exec_module(trial)
OUT = os.path.join(HERE, "..", "crates", "demido-core", "src", "sight")
for name in ["receipt", "bars", "error", "sign", "table", "code"]:
    im = getattr(trial, name)()
    im.save(os.path.join(OUT, f"{name}.png"), "PNG", optimize=True)
    print(name, os.path.getsize(os.path.join(OUT, f"{name}.png")), "bytes")
