"""Where the SCK3 pictures are.

`SCK3_ICONS` lists the pack's white icon folders, separated by `;` (`:` off Windows), newest
first: Icons/SCK3_4-0-1_Icons_byKVT_V2_ffffff_white, then SCK3_IconPack_v3-0-260212_white_original
for the icons 4.0.1 dropped (sheets 23 and 24). A file is taken from the first folder that has it.
"""
import os

DIRS = [d for d in os.environ["SCK3_ICONS"].split(os.pathsep) if d]


def src(name):
    """The path of the pack's picture `name`."""
    for folder in DIRS:
        path = os.path.join(folder, name)
        if os.path.exists(path):
            return path
    raise FileNotFoundError(f"{name} is in none of SCK3_ICONS")
